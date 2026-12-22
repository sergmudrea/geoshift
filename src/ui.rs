//! Панель управления: локальный веб-сервер и состояние, которое читает расширение браузера.

use crate::{
    browser, check, data_dir,
    geo::{Geocoder, Place, Point},
    nmea,
    profile::Profile,
    track::{Fix, Rng, Track},
    STOP,
};
use anyhow::{anyhow, bail, Context, Result};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    fs,
    io::Write,
    net::{TcpListener, TcpStream},
    path::Path,
    process::Command,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    thread,
    time::{Duration, Instant},
};
use time::OffsetDateTime;
use tiny_http::{Header, Method, Request, Response, Server};

/// Порт записан и в manifest.json расширения, поэтому он постоянный.
pub const PORT: u16 = 47800;

const EXTENSION: &[(&str, &[u8])] = &[
    ("manifest.json", include_bytes!("../extension/manifest.json")),
    ("background.js", include_bytes!("../extension/background.js")),
    ("panel.js", include_bytes!("../extension/panel.js")),
    ("popup.html", include_bytes!("../extension/popup.html")),
    ("popup.js", include_bytes!("../extension/popup.js")),
    ("icon16.png", include_bytes!("../extension/icon16.png")),
    ("icon48.png", include_bytes!("../extension/icon48.png")),
    ("icon128.png", include_bytes!("../extension/icon128.png")),
];

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Start {
    place: Place,
    #[serde(default)]
    speed: f64,
    #[serde(default = "default_accuracy")]
    accuracy: f64,
    seed: Option<u64>,
}

fn default_accuracy() -> f64 {
    15.0
}

#[derive(Deserialize)]
struct Access {
    target: String,
    allow: bool,
}

#[derive(Deserialize)]
struct Save {
    name: String,
    request: Start,
}

#[derive(Deserialize)]
struct Id {
    id: String,
}

#[cfg(windows)]
use crate::access;
#[cfg(not(windows))]
mod access {
    const NO: &str = "работает только в Windows";
    pub fn read() -> serde_json::Value {
        serde_json::json!({"supported": false})
    }
    pub fn write(_: &str, _: bool) -> anyhow::Result<()> {
        anyhow::bail!(NO)
    }
    pub fn write_device(_: bool) -> anyhow::Result<()> {
        anyhow::bail!(NO)
    }
}

/// Одно «живое» место: точка дрейфует или идёт по улице.
struct Live {
    rev: u64,
    seed: u64,
    profile: Profile,
    line: Vec<Point>,
    track: Track,
    fix: Fix,
    at: Instant,
}

impl Live {
    fn new(geocoder: &str, s: &Start) -> Result<Live> {
        if !(0.0..=1000.0).contains(&s.speed) || !(0.0..=10_000.0).contains(&s.accuracy) {
            bail!("скорость должна быть 0–1000 км/ч, точность 0–10000 м");
        }
        let now = OffsetDateTime::now_utc().unix_timestamp_nanos() as u64;
        // В поле ввода удобнее короткое число.
        let seed = s.seed.unwrap_or(now / 1000 % 1_000_000);
        let coder = Geocoder { base: geocoder.into(), cache: Some(data_dir().join("cache")) };
        let r = coder.resolve(&s.place, Rng::new(seed).unit())?;
        let profile = Profile::new(&s.place, &r);
        let mut track = Track::new(&r, s.speed, s.accuracy, seed);
        let fix = track.next(1.0);
        Ok(Live { rev: now / 1_000_000, seed, profile, line: r.line, track, fix, at: Instant::now() })
    }

    /// Читателей может быть несколько, а время для точки одно.
    fn fix(&mut self) -> Fix {
        let dt = self.at.elapsed().as_secs_f64();
        if dt >= 0.9 {
            self.fix = self.track.next(dt);
            self.at = Instant::now();
        }
        self.fix
    }

    fn json(&mut self) -> Value {
        json!({
            "fix": self.fix(), "rev": self.rev, "seed": self.seed.to_string(),
            "profile": self.profile, "line": self.line,
        })
    }
}

#[derive(Clone, Deserialize, Serialize)]
struct Saved {
    id: String,
    name: String,
    request: Start,
}

/// GPS-поток для одной программы: своё место, свой COM- или TCP-порт.
#[derive(Clone, Deserialize, Serialize)]
struct FeedConfig {
    place: String,
    target: String,
}

struct Feed {
    config: FeedConfig,
    stop: Arc<AtomicBool>,
    status: Arc<Mutex<String>>,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(default)]
struct Config {
    places: Vec<Saved>,
    feeds: Vec<FeedConfig>,
}

#[derive(Default)]
struct Inner {
    on: bool,
    main: Option<Live>,
    live: HashMap<String, Live>,
    saved: Vec<Saved>,
    feeds: Vec<Feed>,
}

impl Inner {
    fn place(&mut self, id: &str) -> Option<&mut Live> {
        match (self.on, id) {
            (false, _) => None,
            (_, "main") => self.main.as_mut(),
            _ => self.live.get_mut(id),
        }
    }

    fn store(&self) -> Result<()> {
        let c = Config {
            places: self.saved.clone(),
            feeds: self.feeds.iter().map(|f| f.config.clone()).collect(),
        };
        fs::create_dir_all(data_dir())?;
        fs::write(data_dir().join("config.json"), serde_json::to_string_pretty(&c)?).context("не сохранились настройки")
    }
}

struct App {
    geocoder: String,
    inner: Mutex<Inner>,
}

impl App {
    fn new(geocoder: &str) -> Arc<App> {
        let app = Arc::new(App { geocoder: geocoder.into(), inner: Mutex::new(Inner::default()) });
        let text = fs::read_to_string(data_dir().join("config.json")).unwrap_or_default();
        let c: Config = serde_json::from_str(&text).unwrap_or_default();
        app.inner.lock().unwrap().saved = c.places.clone();
        for f in c.feeds {
            if let Err(e) = app.add_feed(f) {
                eprintln!("GPS-поток не восстановлен: {e:#}");
            }
        }
        // Адреса обычно уже в кеше, но сеть может понадобиться: панель этого не ждёт.
        let a = app.clone();
        thread::spawn(move || {
            for p in c.places {
                match Live::new(&a.geocoder, &p.request) {
                    Ok(l) => drop(a.inner.lock().unwrap().live.insert(p.id, l)),
                    Err(e) => eprintln!("Место «{}» не загружено: {e:#}", p.name),
                }
            }
        });
        app
    }

    fn state(&self) -> Value {
        let mut guard = self.inner.lock().unwrap();
        let i = &mut *guard;
        let main = i.main.as_mut().map(Live::json);
        let places: serde_json::Map<_, _> = i
            .saved
            .iter()
            .map(|s| {
                let mut v = i.live.get_mut(&s.id).map_or(json!({}), Live::json);
                v["name"] = json!(s.name);
                v["request"] = json!(s.request);
                (s.id.clone(), v)
            })
            .collect();
        let feeds: Vec<_> = i
            .feeds
            .iter()
            .map(|f| json!({"place": f.config.place, "target": f.config.target, "status": *f.status.lock().unwrap()}))
            .collect();
        json!({"app": "geoshift", "on": i.on, "main": main, "places": places, "feeds": feeds})
    }

    fn start(&self, s: Start) -> Result<()> {
        let live = Live::new(&self.geocoder, &s)?;
        let mut i = self.inner.lock().unwrap();
        i.main = Some(live);
        i.on = true;
        Ok(())
    }

    fn save_place(&self, s: Save) -> Result<()> {
        let name: String = s.name.trim().chars().take(60).collect();
        if name.is_empty() {
            bail!("дайте месту название");
        }
        let live = Live::new(&self.geocoder, &s.request)?;
        let mut i = self.inner.lock().unwrap();
        // То же название — то же место: правила сайтов и потоки продолжают на него ссылаться.
        let id = match i.saved.iter_mut().find(|p| p.name == name) {
            Some(p) => {
                p.request = s.request;
                p.id.clone()
            }
            None => {
                let id = format!("p{}", live.rev);
                i.saved.push(Saved { id: id.clone(), name, request: s.request });
                id
            }
        };
        i.live.insert(id, live);
        i.store()
    }

    fn remove_place(&self, id: &str) -> Result<()> {
        let mut i = self.inner.lock().unwrap();
        i.saved.retain(|p| p.id != id);
        i.live.remove(id);
        i.feeds.retain(|f| {
            let keep = f.config.place != id;
            f.stop.store(!keep, Ordering::Relaxed);
            keep
        });
        i.store()
    }

    fn add_feed(self: &Arc<Self>, config: FeedConfig) -> Result<()> {
        let mut config = config;
        config.target = config.target.trim().to_string();
        let mut i = self.inner.lock().unwrap();
        if config.place != "main" && !i.saved.iter().any(|p| p.id == config.place) {
            bail!("такого места нет");
        }
        if i.feeds.iter().any(|f| f.config.target.eq_ignore_ascii_case(&config.target)) {
            bail!("{} уже занят другим потоком", config.target);
        }
        let out = Output::open(&config.target)?;
        let (stop, status) = (Arc::new(AtomicBool::new(false)), Arc::new(Mutex::new(String::new())));
        let (app, place, s, st) = (self.clone(), config.place.clone(), stop.clone(), status.clone());
        thread::spawn(move || feed(&app, &place, out, &s, &st));
        i.feeds.push(Feed { config, stop, status });
        i.store()
    }

    fn remove_feed(&self, target: &str) -> Result<()> {
        let mut i = self.inner.lock().unwrap();
        i.feeds.retain(|f| {
            let keep = f.config.target != target;
            f.stop.store(!keep, Ordering::Relaxed);
            keep
        });
        i.store()
    }
}

enum Output {
    Serial(Box<dyn serialport::SerialPort>),
    Tcp(TcpListener, Vec<TcpStream>),
}

impl Output {
    /// Число — TCP-порт на этом компьютере, иначе имя COM-порта.
    fn open(target: &str) -> Result<Output> {
        if let Ok(port) = target.parse::<u16>() {
            let l = TcpListener::bind(("127.0.0.1", port)).with_context(|| format!("порт {port} занят"))?;
            l.set_nonblocking(true)?;
            return Ok(Output::Tcp(l, vec![]));
        }
        let known = serialport::available_ports().unwrap_or_default();
        if !known.iter().any(|p| p.port_name.eq_ignore_ascii_case(target)) {
            bail!("нет COM-порта «{target}»; укажите COM-порт или число, например 10110");
        }
        let s = serialport::new(target, 9600).timeout(Duration::from_secs(2)).open();
        Ok(Output::Serial(s.with_context(|| format!("{target} не открылся"))?))
    }

    fn send(&mut self, text: &str) -> String {
        match self {
            // Тайм-аут значит, что на другом конце пары портов никто не читает.
            Output::Serial(s) => match s.write_all(text.as_bytes()) {
                Ok(()) => "передаётся".into(),
                Err(_) => "порт никто не читает".into(),
            },
            Output::Tcp(l, clients) => {
                while let Ok((s, _)) = l.accept() {
                    let _ = s.set_nonblocking(false);
                    let _ = s.set_write_timeout(Some(Duration::from_millis(500)));
                    clients.push(s);
                }
                clients.retain_mut(|s| s.write_all(text.as_bytes()).is_ok());
                if clients.is_empty() { "ждёт программу".into() } else { "передаётся".into() }
            }
        }
    }
}

fn feed(app: &App, place: &str, mut out: Output, stop: &AtomicBool, status: &Mutex<String>) {
    while !stop.load(Ordering::Relaxed) && !STOP.load(Ordering::Relaxed) {
        let fix = app.inner.lock().unwrap().place(place).map(Live::fix);
        // Выключено — поток молчит, как приёмник без питания.
        let text = fix.map(|f| nmea::sentences(&f, OffsetDateTime::now_utc()));
        let now = text.map_or("выключено".into(), |t| out.send(&t));
        *status.lock().unwrap() = now;
        thread::sleep(Duration::from_secs(1));
    }
}

/// Папка постоянная: Chrome запоминает путь к распакованному расширению.
fn write_extension(dir: &Path) -> Result<()> {
    fs::create_dir_all(dir)?;
    for (name, body) in EXTENSION {
        fs::write(dir.join(name), body).with_context(|| format!("не записать {}", dir.join(name).display()))?;
    }
    Ok(())
}

fn open(target: &str) {
    let r = if cfg!(windows) {
        Command::new("rundll32").args(["url.dll,FileProtocolHandler", target]).spawn()
    } else {
        Command::new("xdg-open").arg(target).spawn()
    };
    if r.is_err() {
        println!("Откройте вручную: {target}");
    }
}

fn header<'a>(r: &'a Request, name: &'static str) -> &'a str {
    r.headers().iter().find(|h| h.field.equiv(name)).map_or("", |h| h.value.as_str())
}

/// Чужой сайт не должен управлять панелью: проверяем Host (DNS rebinding) и Origin (CSRF).
fn allowed(post: bool, path: &str, host: &str, origin: &str) -> bool {
    let own = format!("127.0.0.1:{PORT}");
    let check_frame = path.starts_with("/check/") && host == format!("localhost:{PORT}");
    if host != own && !check_frame {
        return false;
    }
    !post || origin == format!("http://{own}")
}

fn read<T: DeserializeOwned>(req: &mut Request) -> Result<T> {
    serde_json::from_reader(req.as_reader()).map_err(|e| anyhow!("неверный запрос: {e}"))
}

/// Команды панели. None — такого пути нет.
fn command(app: &Arc<App>, path: &str, req: &mut Request) -> Option<Result<Value>> {
    let done = |r: Result<()>| r.map(|_| app.state());
    let access = |r: Result<()>| r.map(|_| access::read());
    Some(match path {
        "/api/start" => done(read(req).and_then(|s| app.start(s))),
        "/api/stop" | "/api/on" => {
            app.inner.lock().unwrap().on = path.ends_with("on");
            done(Ok(()))
        }
        "/api/places" => done(read(req).and_then(|s| app.save_place(s))),
        "/api/places/remove" => done(read(req).and_then(|i: Id| app.remove_place(&i.id))),
        "/api/feeds" => done(read(req).and_then(|f| app.add_feed(f))),
        "/api/feeds/remove" => done(read(req).and_then(|i: Id| app.remove_feed(&i.id))),
        "/api/access" => access(read(req).and_then(|a: Access| match a.target.as_str() {
            "device" => access::write_device(a.allow),
            t => access::write(t, a.allow),
        })),
        "/api/settings" => {
            open("ms-settings:privacy-location");
            Ok(json!({}))
        }
        "/api/chrome" | "/api/edge" => {
            // Панель нужна в том браузере, где стоит расширение, а он не всегда основной.
            let edge = path.ends_with("edge");
            let exe = browser::installed().into_iter().find(|p| p.ends_with("msedge.exe") == edge);
            match exe.map(|e| Command::new(e).arg(format!("http://127.0.0.1:{PORT}/")).spawn()) {
                Some(Ok(_)) => Ok(json!({})),
                _ => Err(anyhow!("{} не найден", if edge { "Edge" } else { "Chrome" })),
            }
        }
        _ => return None,
    })
}

fn page(app: &App, ext: &Path, path: &str, req: &Request) -> Option<(&'static str, Vec<u8>)> {
    const HTML: &str = "text/html; charset=utf-8";
    const JS: &str = "text/javascript; charset=utf-8";
    const CSS: &str = "text/css; charset=utf-8";
    const JSON: &str = "application/json";
    Some(match path {
        "/" => (HTML, include_bytes!("../ui/index.html").to_vec()),
        "/app.js" => (JS, include_bytes!("../ui/app.js").to_vec()),
        "/style.css" => (CSS, include_bytes!("../ui/style.css").to_vec()),
        "/leaflet.js" => (JS, include_bytes!("../ui/leaflet.js").to_vec()),
        "/leaflet.css" => (CSS, include_bytes!("../ui/leaflet.css").to_vec()),
        "/icon.png" => ("image/png", include_bytes!("../extension/icon48.png").to_vec()),
        "/check/" => (HTML, format!("{}{}", check::PAGE, include_str!("../ui/check.html")).into()),
        "/check/sw.js" => (JS, check::SW.into()),
        "/check/lang" => ("text/plain", header(req, "Accept-Language").into()),
        "/api/state" => (JSON, app.state().to_string().into()),
        "/api/access" => (JSON, access::read().to_string().into()),
        "/api/info" => {
            let ports: Vec<_> = serialport::available_ports().unwrap_or_default().into_iter().map(|p| p.port_name).collect();
            let v = json!({"version": env!("CARGO_PKG_VERSION"), "extension": ext.display().to_string(), "ports": ports});
            (JSON, v.to_string().into())
        }
        _ => return None,
    })
}

fn handle(app: &Arc<App>, ext: &Path, mut req: Request) {
    let path = req.url().split('?').next().unwrap_or("/").to_string();
    let post = *req.method() == Method::Post;
    let (code, mime, body) = if !allowed(post, &path, header(&req, "Host"), header(&req, "Origin")) {
        (403, "text/plain", vec![])
    } else if post {
        match command(app, &path, &mut req) {
            Some(Ok(v)) => (200, "application/json", v.to_string().into()),
            Some(Err(e)) => (400, "application/json", json!({"error": format!("{e:#}")}).to_string().into()),
            None => (404, "text/plain", vec![]),
        }
    } else {
        page(app, ext, &path, &req).map_or((404, "text/plain", vec![]), |(m, b)| (200, m, b))
    };
    let mut res = Response::from_data(body).with_status_code(code);
    for (k, v) in [("Content-Type", mime), ("Cache-Control", "no-store"), ("X-Content-Type-Options", "nosniff")] {
        res.add_header(Header::from_bytes(k, v).unwrap());
    }
    let _ = req.respond(res);
}

fn already_running() -> bool {
    let agent: ureq::Agent =
        ureq::Agent::config_builder().proxy(None).timeout_global(Some(Duration::from_secs(2))).build().into();
    let Ok(mut r) = agent.get(format!("http://127.0.0.1:{PORT}/api/state")).call() else { return false };
    r.body_mut().read_json::<Value>().is_ok_and(|v| v["app"] == "geoshift")
}

pub fn run(geocoder: &str, open_page: bool) -> Result<()> {
    let url = format!("http://127.0.0.1:{PORT}/");
    let server = match Server::http(("127.0.0.1", PORT)) {
        Ok(s) => Arc::new(s),
        Err(_) if already_running() => {
            println!("Geoshift уже запущен: {url}");
            if open_page {
                open(&url);
            }
            return Ok(());
        }
        Err(e) => bail!("порт {PORT} занят другой программой: {e}"),
    };
    let ext = data_dir().join("extension");
    write_extension(&ext)?;
    println!("Панель: {url}\nРасширение: {}\n\nНе закрывайте это окно, пока идёт тест. Ctrl+C — стоп.", ext.display());
    if open_page {
        open(&url);
    }
    let app = App::new(geocoder);
    while !STOP.load(Ordering::Relaxed) {
        if let Some(req) = server.recv_timeout(Duration::from_millis(300))? {
            let (app, ext) = (app.clone(), ext.clone());
            thread::spawn(move || handle(&app, &ext, req));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn foreign_sites_are_rejected() {
        let own = format!("127.0.0.1:{PORT}");
        let origin = format!("http://{own}");
        assert!(allowed(true, "/api/start", &own, &origin));
        assert!(allowed(false, "/api/state", &own, ""));
        assert!(allowed(false, "/check/", &format!("localhost:{PORT}"), ""));
        assert!(!allowed(true, "/api/start", &own, "https://evil.example"));
        assert!(!allowed(true, "/api/start", &own, ""));
        assert!(!allowed(false, "/api/state", "evil.example:47800", ""));
        assert!(!allowed(false, "/api/state", &format!("localhost:{PORT}"), ""));
    }

    #[test]
    fn extension_matches_program() {
        let m: Value = serde_json::from_slice(EXTENSION[0].1).unwrap();
        assert_eq!(m["version"], env!("CARGO_PKG_VERSION"));
        assert_eq!(m["host_permissions"][0], format!("http://127.0.0.1:{PORT}/*"));
    }
}
