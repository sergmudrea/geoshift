//! Control panel: a local web server and the state read by the browser extension.
//! Панель управления: локальный веб-сервер и состояние, которое читает расширение браузера.

use crate::{
    browser, capsule, check, data_dir, front,
    geo::{Geocoder, Place, Point},
    lang, mozilla, nmea, route,
    profile::Profile,
    track::{Fix, Rng, Track},
    web::{self, Request},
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

/// The port is also in the extension's manifest.json, so it is fixed.
/// Порт записан и в manifest.json расширения, поэтому он постоянный.
pub const PORT: u16 = 47800;

const EXTENSION: &[(&str, &[u8])] = &[
    ("manifest.json", include_bytes!("../extension/manifest.json")),
    ("background.js", include_bytes!("../extension/background.js")),
    ("panel.js", include_bytes!("../extension/panel.js")),
    ("options.html", include_bytes!("../extension/options.html")),
    ("options.js", include_bytes!("../extension/options.js")),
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
struct Mozilla {
    on: Option<bool>,
    place: Option<String>,
}

#[derive(Deserialize)]
struct Move {
    id: String,
    place: String,
}

#[derive(Deserialize)]
struct Id {
    id: String,
}

#[cfg(windows)]
use crate::access;
#[cfg(not(windows))]
mod access {
    pub fn read() -> serde_json::Value {
        serde_json::json!({"supported": false})
    }
    pub fn write(_: &str, _: bool) -> anyhow::Result<()> {
        anyhow::bail!("{}", s!("works only on Windows", "работает только в Windows"))
    }
    pub fn gps_state() -> serde_json::Value {
        serde_json::json!({"available": false, "installed": false})
    }
    pub fn gps_set(_: bool) -> anyhow::Result<()> {
        anyhow::bail!("{}", s!("works only on Windows", "работает только в Windows"))
    }
    pub fn gps_write(_: Option<crate::track::Fix>) {}
    pub fn write_device(_: bool) -> anyhow::Result<()> {
        anyhow::bail!("{}", s!("works only on Windows", "работает только в Windows"))
    }
}

/// One live place: the point drifts or moves along the street.
/// Одно «живое» место: точка дрейфует или идёт по улице.
struct Live {
    /// Short name for the panel. / Короткое название для панели.
    title: String,
    request: Start,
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
            bail!("{}", t!("speed must be 0-1000 km/h, accuracy 0-10000 m", "скорость должна быть 0–1000 км/ч, точность 0–10000 м"));
        }
        let now = OffsetDateTime::now_utc().unix_timestamp_nanos() as u64;
        // A short number is easier to type. / В поле ввода удобнее короткое число.
        let seed = s.seed.unwrap_or(now / 1000 % 1_000_000);
        let coder = Geocoder { base: geocoder.into(), cache: Some(data_dir().join("cache")) };
        let r = coder.resolve(&s.place, Rng::new(seed).unit())?;
        let mut profile = Profile::new(&s.place, &r);
        let p = &s.place;
        let title = match (&p.name, &p.street, p.city.as_ref().or(p.country.as_ref())) {
            (Some(n), _, _) => {
                if p.lat.is_some() {
                    profile.label = n.clone();
                }
                n.clone()
            }
            (_, Some(s), Some(c)) => [s.as_str(), p.house.as_deref().unwrap_or("")].join(" ").trim().to_string() + ", " + c,
            (_, _, Some(c)) => c.clone(),
            _ => profile.label.split(", ").take(2).collect::<Vec<_>>().join(", "),
        };
        let mut track = Track::new(&r, s.speed, s.accuracy, seed);
        let fix = track.next(1.0);
        Ok(Live { title, request: s.clone(), rev: now / 1_000_000, seed, profile, line: r.line, track, fix, at: Instant::now() })
    }

    /// There may be several readers, but the point has one clock.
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
            "title": self.title, "request": self.request, "fix": self.fix(), "rev": self.rev, "seed": self.seed.to_string(),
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

/// GPS feed for one program: its own place and its own COM or TCP port.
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
    lang: Option<String>,
    firefox: Option<String>,
    capsules: Vec<capsule::Config>,
    routes: Vec<route::Route>,
    fronts: Vec<front::Rule>,
}

struct Capsule {
    config: capsule::Config,
    handle: capsule::Handle,
}

#[derive(Default)]
struct Inner {
    on: bool,
    main: Option<Live>,
    live: HashMap<String, Live>,
    saved: Vec<Saved>,
    feeds: Vec<Feed>,
    lang: Option<String>,
    /// Place for Firefox, None means the current one. / Место для Firefox, None — текущее.
    firefox: Option<String>,
    capsules: Vec<Capsule>,
    routes: Vec<route::Route>,
    fronts: Vec<front::Rule>,
    /// Rule of the active window now. / Правило активного окна сейчас.
    front: Option<String>,
}

impl Inner {
    fn place(&mut self, id: &str) -> Option<&mut Live> {
        match (self.on, id) {
            (false, _) => None,
            (_, "main") => self.main.as_mut(),
            _ => self.live.get_mut(id),
        }
    }

    /// Point for the system: the active window's place, otherwise the current one.
    /// Точка для системы: место активного окна, иначе текущее.
    fn system(&mut self, program: Option<&str>) -> Option<(String, Fix)> {
        let rule = program.and_then(|p| front::find(&self.fronts, p)).cloned();
        self.front = rule.as_ref().map(|r| r.id.clone());
        // A place that has not loaded yet is no reason to give out the real one.
        // Место ещё не загрузилось — это не повод отдавать настоящее.
        let id = rule.map(|r| r.place).filter(|p| self.live.contains_key(p)).unwrap_or("main".into());
        let fix = self.place(&id)?.fix();
        Some((id, fix))
    }

    fn store(&self) -> Result<()> {
        let c = Config {
            places: self.saved.clone(),
            feeds: self.feeds.iter().map(|f| f.config.clone()).collect(),
            lang: self.lang.clone(),
            firefox: self.firefox.clone(),
            capsules: self.capsules.iter().map(|c| c.config.clone()).collect(),
            routes: self.routes.clone(),
            fronts: self.fronts.clone(),
        };
        fs::create_dir_all(data_dir())?;
        route::write_private(&data_dir().join("config.json"), &serde_json::to_string_pretty(&c)?).context(s!("could not save settings", "не сохранились настройки"))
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
        if let Some(l) = &c.lang {
            lang::set(l);
        }
        {
            let mut i = app.inner.lock().unwrap();
            i.saved = c.places.clone();
            i.lang = c.lang;
            i.firefox = c.firefox;
            i.routes = c.routes;
            i.fronts = c.fronts;
            i.capsules = c.capsules.into_iter().map(|config| Capsule { config, handle: Default::default() }).collect();
        }
        for f in c.feeds {
            if let Err(e) = app.add_feed(f) {
                eprintln!("{}", t!("GPS feed not restored: {e:#}", "GPS-поток не восстановлен: {e:#}"));
            }
        }
        // Addresses are usually cached but may need the network: the panel does not wait.
        // Адреса обычно уже в кеше, но сеть может понадобиться: панель этого не ждёт.
        let a = app.clone();
        thread::spawn(move || {
            for p in c.places {
                match Live::new(&a.geocoder, &p.request) {
                    Ok(l) => drop(a.inner.lock().unwrap().live.insert(p.id, l)),
                    Err(e) => eprintln!("{}", t!("Place \"{}\" not loaded: {e:#}", "Место «{}» не загружено: {e:#}", p.name)),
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
        let capsules: Vec<_> = i
            .capsules
            .iter()
            .map(|c| {
                let mut v = json!(c.config);
                v["running"] = json!(c.handle.running.load(Ordering::Relaxed));
                v["status"] = json!(*c.handle.status.lock().unwrap());
                v
            })
            .collect();
        let routes: Vec<_> = i.routes.iter().map(route::Route::public).collect();
        json!({"fronts": i.fronts, "front": i.front, "routes": routes, "routing": route::status(&route_dir()), "capsules": capsules, "app": "geoshift", "lang": lang::code(), "firefox": i.firefox, "on": i.on, "main": main, "places": places, "feeds": feeds})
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
            bail!("{}", t!("give the place a name", "дайте месту название"));
        }
        let live = Live::new(&self.geocoder, &s.request)?;
        let mut i = self.inner.lock().unwrap();
        // Same name, same place: site rules and feeds keep pointing to it.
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
        i.fronts.retain(|r| r.place != id);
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
            bail!("{}", t!("no such place", "такого места нет"));
        }
        if i.feeds.iter().any(|f| f.config.target.eq_ignore_ascii_case(&config.target)) {
            bail!("{}", t!("{} is used by another feed", "{} уже занят другим потоком", config.target));
        }
        let out = Output::open(&config.target)?;
        let (stop, status) = (Arc::new(AtomicBool::new(false)), Arc::new(Mutex::new(String::new())));
        let (app, place, s, st) = (self.clone(), config.place.clone(), stop.clone(), status.clone());
        thread::spawn(move || feed(&app, &place, out, &s, &st));
        i.feeds.push(Feed { config, stop, status });
        i.store()
    }

    fn save_capsule(&self, mut c: capsule::Config) -> Result<()> {
        c.check()?;
        let mut i = self.inner.lock().unwrap();
        if c.place != "main" && !i.saved.iter().any(|p| p.id == c.place) {
            bail!("{}", s!("no such place", "такого места нет"));
        }
        if i.capsules.iter().any(|o| o.config.name == c.name) {
            bail!("{}", s!("a capsule with this name already exists", "капсула с таким названием уже есть"));
        }
        c.id = format!("c{}", next_id());
        i.capsules.push(Capsule { config: c, handle: Default::default() });
        i.store()
    }

    fn save_route(&self, mut r: route::Route) -> Result<()> {
        r.check()?;
        let mut i = self.inner.lock().unwrap();
        // One program, one address: a new entry replaces the old one. / Одна программа — один адрес: новая запись заменяет старую.
        i.routes.retain(|o| !o.program.eq_ignore_ascii_case(&r.program));
        r.id = format!("r{}", next_id());
        i.routes.push(r);
        i.store()
    }

    fn remove_route(&self, id: &str) -> Result<()> {
        let mut i = self.inner.lock().unwrap();
        i.routes.retain(|r| r.id != id);
        i.store()
    }

    fn save_front(&self, mut r: front::Rule) -> Result<()> {
        r.check()?;
        let mut i = self.inner.lock().unwrap();
        if r.place != "main" && !i.saved.iter().any(|p| p.id == r.place) {
            bail!("{}", s!("no such place", "такого места нет"));
        }
        let old = i.fronts.iter().position(|o| o.program.eq_ignore_ascii_case(&r.program));
        match old {
            Some(n) => i.fronts[n].place = r.place,
            None => {
                r.id = format!("f{}", next_id());
                i.fronts.push(r);
            }
        }
        i.store()
    }

    /// Changes the place, also in a running capsule. / Меняет место, в том числе у работающей капсулы.
    fn move_capsule(&self, m: Move) -> Result<()> {
        let mut i = self.inner.lock().unwrap();
        if m.place != "main" && !i.saved.iter().any(|p| p.id == m.place) {
            bail!("{}", s!("no such place", "такого места нет"));
        }
        i.capsules.iter_mut().filter(|c| c.config.id == m.id).for_each(|c| c.config.place = m.place.clone());
        i.store()
    }

    fn capsule(&self, id: &str) -> Result<(capsule::Config, capsule::Handle)> {
        let i = self.inner.lock().unwrap();
        let c = i.capsules.iter().find(|c| c.config.id == id);
        c.map(|c| (c.config.clone(), c.handle.clone())).context(s!("no such capsule", "такой капсулы нет"))
    }

    fn start_capsule(self: &Arc<Self>, id: &str) -> Result<()> {
        let (config, handle) = self.capsule(id)?;
        let (app, key) = (self.clone(), id.to_string());
        let source = move || {
            let mut i = app.inner.lock().unwrap();
            let place = i.capsules.iter().find(|c| c.config.id == key)?.config.place.clone();
            let live = i.place(&place)?;
            Some((live.rev, live.profile.clone(), live.fix()))
        };
        if source().is_none() {
            bail!("{}", s!("this place is off: apply a place or turn the override on", "это место выключено: примените место или включите подмену"));
        }
        capsule::start(config, data_dir().join("capsules").join(id), Box::new(source), handle)
    }

    /// Also deletes the capsule's own browser profile. / Удаляет и собственный профиль капсулы.
    fn remove_capsule(&self, id: &str) -> Result<()> {
        let (config, handle) = self.capsule(id)?;
        handle.stop.store(true, Ordering::Relaxed);
        if !handle.wait() {
            bail!("{}", s!("the capsule did not close, close its window", "капсула не закрылась, закройте её окно"));
        }
        let dir = data_dir().join("capsules").join(&config.id);
        if dir.exists() {
            fs::remove_dir_all(&dir).with_context(|| t!("could not delete {}", "не удалить {}", dir.display()))?;
        }
        let snap = browser::snap_dir(&dir);
        if snap.exists() {
            fs::remove_dir_all(snap)?;
        }
        let mut i = self.inner.lock().unwrap();
        i.capsules.retain(|c| c.config.id != id);
        i.store()
    }

    fn close_capsules(&self) {
        let all: Vec<_> = self.inner.lock().unwrap().capsules.iter().map(|c| c.handle.clone()).collect();
        all.iter().for_each(|h| h.stop.store(true, Ordering::Relaxed));
        all.iter().for_each(|h| {
            h.wait();
        });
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

/// Time in milliseconds, but never the same twice. / Время в миллисекундах, но без повторов.
fn next_id() -> i64 {
    static LAST: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0);
    let now = (OffsetDateTime::now_utc().unix_timestamp_nanos() / 1_000_000) as i64;
    let last = LAST.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |l| Some(now.max(l + 1))).unwrap_or(now);
    now.max(last + 1)
}

fn route_dir() -> std::path::PathBuf {
    data_dir().join("route")
}

enum Output {
    Serial(Box<dyn serialport::SerialPort>),
    Tcp(TcpListener, Vec<TcpStream>),
}

impl Output {
    /// A number is a TCP port on this computer, anything else is a COM port.
    /// Число — TCP-порт на этом компьютере, иначе имя COM-порта.
    fn open(target: &str) -> Result<Output> {
        if let Ok(port) = target.parse::<u16>() {
            let l = TcpListener::bind(("127.0.0.1", port)).with_context(|| t!("port {port} is in use", "порт {port} занят"))?;
            l.set_nonblocking(true)?;
            return Ok(Output::Tcp(l, vec![]));
        }
        let known = serialport::available_ports().unwrap_or_default();
        // Virtual pairs from socat are not listed. / Виртуальных пар из socat в списке нет.
        let device = target.starts_with("/dev/") && !target.contains("..") && Path::new(target).exists();
        if !device && !known.iter().any(|p| p.port_name.eq_ignore_ascii_case(target)) {
            bail!("{}", t!("no COM port \"{target}\"; enter a COM port or a number such as 10110", "нет COM-порта «{target}»; укажите COM-порт или число, например 10110"));
        }
        let s = serialport::new(target, 9600).timeout(Duration::from_secs(2)).open();
        Ok(Output::Serial(s.with_context(|| t!("could not open {target}", "{target} не открылся"))?))
    }

    fn send(&mut self, text: &str) -> String {
        match self {
            // A timeout means nobody reads the other end of the port pair.
            // Тайм-аут значит, что на другом конце пары портов никто не читает.
            Output::Serial(s) => match s.write_all(text.as_bytes()) {
                Ok(()) => s!("sending", "передаётся").into(),
                Err(_) => s!("nobody reads the port", "порт никто не читает").into(),
            },
            Output::Tcp(l, clients) => {
                while let Ok((s, _)) = l.accept() {
                    let _ = s.set_nonblocking(false);
                    let _ = s.set_write_timeout(Some(Duration::from_millis(500)));
                    clients.push(s);
                }
                clients.retain_mut(|s| s.write_all(text.as_bytes()).is_ok());
                if clients.is_empty() { s!("waiting for a program", "ждёт программу").into() } else { s!("sending", "передаётся").into() }
            }
        }
    }
}

fn feed(app: &App, place: &str, mut out: Output, stop: &AtomicBool, status: &Mutex<String>) {
    while !stop.load(Ordering::Relaxed) && !STOP.load(Ordering::Relaxed) {
        let fix = app.inner.lock().unwrap().place(place).map(Live::fix);
        // When off, the feed is silent like an unpowered receiver.
        // Выключено — поток молчит, как приёмник без питания.
        let text = fix.map(|f| nmea::sentences(&f, OffsetDateTime::now_utc()));
        let now = text.map_or(s!("off", "выключено").into(), |t| out.send(&t));
        *status.lock().unwrap() = now;
        thread::sleep(Duration::from_secs(1));
    }
}

/// The folder is permanent: Chrome remembers the path of an unpacked extension.
/// Папка постоянная: Chrome запоминает путь к распакованному расширению.
fn write_extension(dir: &Path) -> Result<()> {
    fs::create_dir_all(dir)?;
    for (name, body) in EXTENSION {
        fs::write(dir.join(name), body).with_context(|| t!("cannot write {}", "не записать {}", dir.join(name).display()))?;
    }
    Ok(())
}

/// Next to the program, where it is easy to find; AppData is hidden and serves as a fallback.
/// Рядом с программой, где папку легко найти; скрытая AppData — запасной вариант.
fn extension_dir() -> Result<std::path::PathBuf> {
    let old = if cfg!(windows) { data_dir().join("extension") } else { crate::home().join("geoshift-extension") };
    let near = std::env::current_exe().ok().and_then(|e| Some(e.parent()?.join("extension")));
    // Installed packages keep programs in system folders, so only an existing folder is used there.
    // Пакеты ставят программы в системные папки, поэтому там берём только уже существующую папку.
    let near = near.filter(|n| cfg!(windows) || n.join("manifest.json").exists());
    if let Some(near) = near.filter(|n| write_extension(n).is_ok()) {
        // Keep an extension loaded from the old folder up to date. / Обновляем и загруженное из старой папки.
        if old.exists() {
            let _ = write_extension(&old);
        }
        return Ok(near);
    }
    write_extension(&old)?;
    Ok(old)
}

/// Time zone and point from a running panel. / Часовой пояс и точка из запущенной панели.
#[cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]
pub fn panel_place() -> Result<(String, Fix)> {
    let agent: ureq::Agent =
        ureq::Agent::config_builder().proxy(None).timeout_global(Some(Duration::from_secs(3))).build().into();
    let no = || s!("the panel is not running", "панель не запущена");
    let v: Value = agent.get(format!("http://127.0.0.1:{PORT}/api/state")).call().with_context(no)?.body_mut().read_json()?;
    if v["on"] != true || v["main"].is_null() {
        bail!("{}", s!("the override is off in the panel", "в панели подмена выключена"));
    }
    let zone = v["main"]["profile"]["timezone"].as_str().unwrap_or("").to_string();
    Ok((zone, serde_json::from_value(v["main"]["fix"].clone())?))
}

fn open(target: &str) {
    let r = if cfg!(windows) {
        Command::new("rundll32").args(["url.dll,FileProtocolHandler", target]).spawn()
    } else {
        Command::new(if cfg!(target_os = "macos") { "open" } else { "xdg-open" }).arg(target).spawn()
    };
    if r.is_err() {
        println!("{}", t!("Open by hand: {target}", "Откройте вручную: {target}"));
    }
}

/// Other sites must not control the panel: check Host (DNS rebinding) and Origin (CSRF).
/// Чужой сайт не должен управлять панелью: проверяем Host (DNS rebinding) и Origin (CSRF).
fn allowed(post: bool, path: &str, host: &str, origin: &str) -> bool {
    let own = format!("127.0.0.1:{PORT}");
    let check_frame = path.starts_with("/check/") && host == format!("localhost:{PORT}");
    if host != own && !check_frame {
        return false;
    }
    // The extension may only switch the language. / Расширению можно только переключать язык.
    !post || origin == format!("http://{own}") || (path == "/api/lang" && origin.starts_with("chrome-extension://"))
}

fn read<T: DeserializeOwned>(req: &Request) -> Result<T> {
    serde_json::from_slice(&req.body).map_err(|e| anyhow!("{}", t!("bad request: {e}", "неверный запрос: {e}")))
}

/// Panel commands. None means no such path. / Команды панели. None — такого пути нет.
fn command(app: &Arc<App>, path: &str, req: &Request) -> Option<Result<Value>> {
    let done = |r: Result<()>| r.map(|_| app.state());
    let access = |r: Result<()>| r.map(|_| access::read());
    Some(match path {
        "/api/start" => done(read(req).and_then(|s| app.start(s))),
        "/api/stop" | "/api/on" => {
            app.inner.lock().unwrap().on = path.ends_with("on");
            done(Ok(()))
        }
        "/api/search" => read(req).and_then(|q: Id| {
            let coder = Geocoder { base: app.geocoder.clone(), cache: Some(data_dir().join("cache")) };
            Ok(json!({"list": coder.suggest(&q.id)?}))
        }),
        "/api/places" => done(read(req).and_then(|s| app.save_place(s))),
        "/api/places/remove" => done(read(req).and_then(|i: Id| app.remove_place(&i.id))),
        "/api/fronts" => done(read(req).and_then(|r| app.save_front(r))),
        "/api/fronts/remove" => done(read(req).and_then(|x: Id| {
            let mut i = app.inner.lock().unwrap();
            i.fronts.retain(|r| r.id != x.id);
            i.store()
        })),
        "/api/routes" => done(read(req).and_then(|x| app.save_route(x))),
        "/api/routes/remove" => done(read(req).and_then(|i: Id| app.remove_route(&i.id))),
        "/api/routes/start" => {
            let routes = app.inner.lock().unwrap().routes.clone();
            done(route::start(&routes, &route_dir()))
        }
        "/api/routes/stop" => {
            route::stop(&route_dir());
            done(Ok(()))
        }
        "/api/gps" => read(req).and_then(|a: Access| access::gps_set(a.allow)).map(|_| access::gps_state()),
        "/api/capsules" => done(read(req).and_then(|c| app.save_capsule(c))),
        "/api/capsules/place" => done(read(req).and_then(|m| app.move_capsule(m))),
        "/api/capsules/start" => done(read(req).and_then(|i: Id| app.start_capsule(&i.id))),
        "/api/capsules/stop" => done(read(req).and_then(|i: Id| {
            app.capsule(&i.id).map(|(_, h)| h.stop.store(true, Ordering::Relaxed))
        })),
        "/api/capsules/remove" => done(read(req).and_then(|i: Id| app.remove_capsule(&i.id))),
        "/api/feeds" => done(read(req).and_then(|f| app.add_feed(f))),
        "/api/feeds/remove" => done(read(req).and_then(|i: Id| app.remove_feed(&i.id))),
        "/api/access" => access(read(req).and_then(|a: Access| match a.target.as_str() {
            "device" => access::write_device(a.allow),
            t => access::write(t, a.allow),
        })),
        "/api/lang" => done(read(req).and_then(|l: Id| {
            lang::set(&l.id);
            let mut i = app.inner.lock().unwrap();
            i.lang = Some(lang::code().into());
            i.store()
        })),
        "/api/firefox" => done(read(req).and_then(|m: Mozilla| {
            if let Some(on) = m.on {
                mozilla::set(on, PORT)?;
            }
            if let Some(p) = m.place {
                let mut i = app.inner.lock().unwrap();
                i.firefox = Some(p).filter(|p| p != "main");
                i.store()?;
            }
            Ok(())
        })),
        "/api/folder" => extension_dir().map(|d| {
            open(&d.display().to_string());
            json!({})
        }),
        "/api/quit" => {
            STOP.store(true, Ordering::Relaxed);
            Ok(json!({}))
        }
        "/api/settings" => {
            open("ms-settings:privacy-location");
            Ok(json!({}))
        }
        "/api/browser" => read(req).and_then(|b: Id| {
            // The panel belongs in the browser that has the extension. Only listed browsers are started.
            // Панель нужна в браузере с расширением. Запускаем только браузеры из списка.
            let found = browser::installed().into_iter().find(|i| i.exe.to_string_lossy() == b.id);
            let exe = found.with_context(|| t!("{} not found", "{} не найден", b.id))?.exe;
            let mut cmd = Command::new(&exe);
            // On macOS a running application gets the address through `open`. / В macOS адрес передаёт `open`.
            if let (true, Some(app)) = (cfg!(target_os = "macos"), exe.ancestors().nth(3)) {
                cmd = Command::new("open");
                cmd.arg("-a").arg(app);
            }
            cmd.arg(format!("http://127.0.0.1:{PORT}/")).spawn()?;
            Ok(json!({}))
        }),
        _ => return None,
    })
}

/// Answer in the format of a network location service. No place means 404: Firefox reports an error,
/// never the real position. / Ответ в формате сетевой службы геолокации. Нет места — 404:
/// Firefox сообщит об ошибке, а не настоящее место.
fn firefox_answer(app: &App) -> Option<(&'static str, Vec<u8>)> {
    let mut i = app.inner.lock().unwrap();
    let id = i.firefox.clone().unwrap_or("main".into());
    let f = i.place(&id)?.fix();
    let v = json!({"location": {"lat": f.point.lat, "lng": f.point.lon}, "accuracy": f.accuracy.max(1.0)});
    Some(("application/json", v.to_string().into()))
}

fn page(app: &App, ext: &Path, path: &str, req: &Request) -> Option<(&'static str, Vec<u8>)> {
    const HTML: &str = "text/html; charset=utf-8";
    const JS: &str = "text/javascript; charset=utf-8";
    const CSS: &str = "text/css; charset=utf-8";
    const JSON: &str = "application/json";
    Some(match path {
        "/" => {
            let html = include_str!("../ui/index.html").replacen("lang=\"en\"", &format!("lang=\"{}\"", lang::code()), 1);
            (HTML, html.into())
        }
        "/i18n.js" => (JS, include_bytes!("../ui/i18n.js").to_vec()),
        "/app.js" => (JS, include_bytes!("../ui/app.js").to_vec()),
        "/style.css" => (CSS, include_bytes!("../ui/style.css").to_vec()),
        "/leaflet.js" => (JS, include_bytes!("../ui/leaflet/leaflet.js").to_vec()),
        "/leaflet.css" => (CSS, include_bytes!("../ui/leaflet/leaflet.css").to_vec()),
        "/icon.png" => ("image/png", include_bytes!("../extension/icon48.png").to_vec()),
        "/check/" => (HTML, format!("{}{}", check::PAGE, include_str!("../ui/check.html")).into()),
        "/check/sw.js" => (JS, check::SW.into()),
        "/check/lang" => ("text/plain", req.header("Accept-Language").into()),
        "/api/state" => (JSON, app.state().to_string().into()),
        "/api/programs" => (JSON, json!({"list": front::open()}).to_string().into()),
        "/api/devices/program" | "/api/devices/android" | "/api/devices/simulator" | "/api/devices/iphone" => {
            let v = match capsule::devices(path.rsplit('/').next().unwrap_or("")) {
                Ok(list) => json!({"list": list}),
                Err(e) => json!({"list": [], "error": format!("{e:#}")}),
            };
            (JSON, v.to_string().into())
        }
        "/api/gps" => (JSON, access::gps_state().to_string().into()),
        "/api/firefox" => (JSON, mozilla::state().to_string().into()),
        "/firefox/geo" => return firefox_answer(app),
        "/api/access" => (JSON, access::read().to_string().into()),
        "/api/info" => {
            let ports: Vec<_> = serialport::available_ports().unwrap_or_default().into_iter().map(|p| p.port_name).collect();
            let v = json!({"version": env!("CARGO_PKG_VERSION"), "extension": ext.display().to_string(), "ports": ports,
                "os": std::env::consts::OS, "engine": route::engine(), "browsers": browser::installed()});
            (JSON, v.to_string().into())
        }
        _ => return None,
    })
}

fn handle(app: &Arc<App>, ext: &Path, stream: &TcpStream) {
    let Some(req) = Request::read(stream) else { return };
    let path = req.path.as_str();
    // Firefox itself asks by POST and without Origin; the request only reads.
    // Сам Firefox обращается через POST и без Origin; запрос только читает.
    let post = req.post && path != "/firefox/geo";
    let (code, mime, body) = if !allowed(post, path, req.header("Host"), req.header("Origin")) {
        (403, "text/plain", vec![])
    } else if post {
        match command(app, path, &req) {
            Some(Ok(v)) => (200, "application/json", v.to_string().into()),
            Some(Err(e)) => (400, "application/json", json!({"error": format!("{e:#}")}).to_string().into()),
            None => (404, "text/plain", vec![]),
        }
    } else {
        page(app, ext, path, &req).map_or((404, "text/plain", vec![]), |(m, b)| (200, m, b))
    };
    web::respond(stream, code, mime, &body);
}

pub fn already_running() -> bool {
    let agent: ureq::Agent =
        ureq::Agent::config_builder().proxy(None).timeout_global(Some(Duration::from_secs(2))).build().into();
    let Ok(mut r) = agent.get(format!("http://127.0.0.1:{PORT}/api/state")).call() else { return false };
    r.body_mut().read_json::<Value>().is_ok_and(|v| v["app"] == "geoshift")
}

pub fn run(geocoder: &str, open_page: bool) -> Result<()> {
    let url = format!("http://127.0.0.1:{PORT}/");
    let server = match TcpListener::bind(("127.0.0.1", PORT)) {
        Ok(s) => s,
        Err(_) if already_running() => {
            println!("{}", t!("Geoshift is already running: {url}", "Geoshift уже запущен: {url}"));
            if open_page {
                open(&url);
            }
            return Ok(());
        }
        Err(e) => bail!("{}", t!("port {PORT} is used by another program: {e}", "порт {PORT} занят другой программой: {e}")),
    };
    let ext = extension_dir()?;
    println!("{}", t!("Panel: {url}\nExtension: {}\n\nKeep this window open during the test. Ctrl+C to stop.", "Панель: {url}\nРасширение: {}\n\nНе закрывайте это окно, пока идёт тест. Ctrl+C — стоп.", ext.display()));
    if open_page {
        open(&url);
    }
    let app = App::new(geocoder);
    let a = app.clone();
    thread::spawn(move || {
        // A new window gets its place at once, the point itself moves every second.
        // Новое окно сразу получает своё место, а сама точка обновляется раз в секунду.
        let (mut last, mut written) = (None, Instant::now() - Duration::from_secs(1));
        while cfg!(windows) && !STOP.load(Ordering::Relaxed) {
            let now = a.inner.lock().unwrap().system(front::active().as_deref());
            let id = now.as_ref().map(|(id, _)| id.clone());
            if id != last || written.elapsed() >= Duration::from_secs(1) {
                access::gps_write(now.map(|(_, fix)| fix));
                (last, written) = (id, Instant::now());
            }
            thread::sleep(Duration::from_millis(200));
        }
    });
    // accept() waits, so a separate thread takes connections and this one watches for the end.
    // accept() ждёт, поэтому соединения принимает отдельный поток, а этот следит за завершением.
    let a = app.clone();
    thread::spawn(move || {
        for stream in server.incoming() {
            match stream {
                Ok(s) => {
                    let (app, ext) = (a.clone(), ext.clone());
                    thread::spawn(move || handle(&app, &ext, &s));
                }
                Err(_) => thread::sleep(Duration::from_millis(50)),
            }
        }
    });
    while !STOP.load(Ordering::Relaxed) {
        thread::sleep(Duration::from_millis(200));
    }
    app.close_capsules();
    route::stop(&route_dir());
    access::gps_write(None);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_never_repeat() {
        let ids: std::collections::HashSet<_> = (0..1000).map(|_| next_id()).collect();
        assert_eq!(ids.len(), 1000);
    }

    #[test]
    fn system_place_follows_the_window() {
        let live = |lat: f64| {
            let p: Start = serde_json::from_value(json!({"place": {"lat": lat, "lon": 10.0}, "accuracy": 0.0})).unwrap();
            Live::new("http://127.0.0.1:9", &p).unwrap()
        };
        let mut i = Inner { on: true, main: Some(live(1.0)), ..Default::default() };
        i.live.insert("p1".into(), live(2.0));
        let rule = |id: &str, program: &str, place: &str| front::Rule { id: id.into(), program: program.into(), place: place.into() };
        i.fronts = vec![rule("f1", "maps.exe", "p1"), rule("f2", "late.exe", "p9")];
        let mut lat = |p| i.system(p).map(|(_, f)| f.point.lat);
        assert_eq!(lat(Some(r"C:\maps.exe")), Some(2.0));
        assert_eq!(lat(Some(r"C:\other.exe")), Some(1.0));
        assert_eq!(lat(Some(r"C:\late.exe")), Some(1.0));
        assert_eq!(lat(None), Some(1.0));
        i.on = false;
        assert!(i.system(Some(r"C:\maps.exe")).is_none());
    }

    #[test]
    fn foreign_sites_are_rejected() {
        let own = format!("127.0.0.1:{PORT}");
        let origin = format!("http://{own}");
        assert!(allowed(true, "/api/start", &own, &origin));
        assert!(allowed(false, "/api/state", &own, ""));
        assert!(allowed(false, "/check/", &format!("localhost:{PORT}"), ""));
        assert!(!allowed(true, "/api/start", &own, "https://evil.example"));
        assert!(!allowed(true, "/api/start", &own, ""));
        assert!(allowed(true, "/api/lang", &own, "chrome-extension://abc"));
        assert!(!allowed(true, "/api/start", &own, "chrome-extension://abc"));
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
