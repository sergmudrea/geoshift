//! Chrome/Edge overridden through the DevTools Protocol, in a separate profile.
//! Chrome/Edge с подменой через DevTools Protocol. Отдельный профиль, основной не трогаем.

use crate::{profile::Profile, track::Fix};
use anyhow::{anyhow, bail, Context, Result};
use serde_json::{json, Value};
use std::{
    collections::{HashMap, VecDeque},
    fs,
    net::{TcpListener, TcpStream},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};
use tungstenite::{Message, WebSocket};

pub struct Options {
    pub exe: Option<PathBuf>,
    pub data_dir: PathBuf,
    pub proxy: Option<String>,
    pub headless: bool,
    /// Do not grant permission in advance: the site asks the user.
    /// Не выдавать разрешение заранее: сайт сам спросит пользователя.
    pub prompt: bool,
    /// Open this address as an app window without tabs. / Открыть адрес окном приложения, без вкладок.
    pub app: Option<String>,
}

pub struct Browser {
    child: Child,
    ws: WebSocket<TcpStream>,
    next_id: u64,
    events: VecDeque<Value>,
    sessions: HashMap<String, Session>,
    profile: Profile,
    last: Option<Fix>,
}

struct Session {
    kind: String,
    target: String,
}

/// An installed browser. / Установленный браузер.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct Installed {
    pub name: String,
    pub exe: PathBuf,
    /// "chromium", "mozilla" or "" / движок или пусто
    pub engine: &'static str,
}

fn engine(exe: &Path) -> &'static str {
    match exe.file_stem().and_then(|s| s.to_str()).unwrap_or("").to_lowercase().as_str() {
        "firefox" | "librewolf" | "waterfox" | "floorp" | "zen" => "mozilla",
        // "browser" is Yandex, "launcher" is Opera. / "browser" — Яндекс, "launcher" — Opera.
        "chrome" | "msedge" | "brave" | "opera" | "launcher" | "vivaldi" | "browser" | "chromium" => "chromium",
        // Names on Linux, FreeBSD and macOS. / Имена в Linux, FreeBSD и macOS.
        "google-chrome" | "google-chrome-stable" | "chromium-browser" | "microsoft-edge" | "microsoft-edge-stable"
        | "brave-browser" | "vivaldi-stable" | "yandex-browser" | "google chrome" | "microsoft edge" | "brave browser"
        | "yandex" => "chromium",
        _ => "",
    }
}

/// `"C:\path\app.exe" --flag` -> path. / Путь из команды запуска.
#[cfg_attr(not(windows), allow(dead_code))]
fn command_path(cmd: &str) -> PathBuf {
    let cmd = cmd.trim();
    match cmd.strip_prefix('"') {
        Some(rest) => rest.split('"').next().unwrap_or(rest).into(),
        None => match cmd.to_lowercase().find(".exe") {
            Some(i) => cmd[..i + 4].into(),
            None => cmd.into(),
        },
    }
}

/// Windows keeps the browser list in the registry, wherever each one is installed.
/// Windows хранит список браузеров в реестре, где бы они ни стояли.
#[cfg(windows)]
fn registered() -> Vec<Installed> {
    use winreg::{enums::*, RegKey};
    const CLIENTS: &str = r"SOFTWARE\Clients\StartMenuInternet";
    let mut out = vec![];
    for (hive, view) in [(HKEY_CURRENT_USER, 0), (HKEY_LOCAL_MACHINE, KEY_WOW64_64KEY), (HKEY_LOCAL_MACHINE, KEY_WOW64_32KEY)] {
        let Ok(root) = RegKey::predef(hive).open_subkey_with_flags(CLIENTS, KEY_READ | view) else { continue };
        for id in root.enum_keys().flatten() {
            let cmd = root.open_subkey(format!(r"{id}\shell\open\command")).and_then(|k| k.get_value::<String, _>(""));
            let Ok(cmd) = cmd else { continue };
            let name = root.open_subkey(&id).and_then(|k| k.get_value::<String, _>("")).unwrap_or(id);
            let exe = command_path(&cmd);
            out.push(Installed { engine: engine(&exe), name, exe });
        }
    }
    out
}

#[cfg(not(windows))]
fn registered() -> Vec<Installed> {
    vec![]
}

/// Chromium first, Chrome ahead of the rest. / Сначала Chromium, Chrome впереди.
pub fn installed() -> Vec<Installed> {
    let mut list = registered();
    let mut known = |name: &str, exe: PathBuf| list.push(Installed { name: name.into(), engine: engine(&exe), exe });
    for var in ["PROGRAMFILES", "PROGRAMFILES(X86)", "LOCALAPPDATA"] {
        if let Some(root) = std::env::var_os(var) {
            known("Google Chrome", Path::new(&root).join(r"Google\Chrome\Application\chrome.exe"));
            known("Microsoft Edge", Path::new(&root).join(r"Microsoft\Edge\Application\msedge.exe"));
        }
    }
    for dir in ["/usr/bin", "/usr/local/bin", "/snap/bin"] {
        for (name, exe) in [
            ("Google Chrome", "google-chrome"),
            ("Google Chrome", "google-chrome-stable"),
            ("Chromium", "chromium"),
            ("Chromium", "chromium-browser"),
            ("Chromium", "chrome"),
            ("Microsoft Edge", "microsoft-edge"),
            ("Brave", "brave-browser"),
            ("Brave", "brave"),
            ("Opera", "opera"),
            ("Vivaldi", "vivaldi"),
            ("Yandex Browser", "yandex-browser"),
            ("Firefox", "firefox"),
        ] {
            known(name, Path::new(dir).join(exe));
        }
    }
    for app in ["Google Chrome", "Chromium", "Microsoft Edge", "Brave Browser", "Opera", "Vivaldi", "Yandex", "Firefox"] {
        let exe = format!("{app}.app/Contents/MacOS/{}", if app == "Firefox" { "firefox" } else { app });
        known(app, Path::new("/Applications").join(&exe));
        known(app, crate::home().join("Applications").join(&exe));
    }
    list.retain(|b| !b.engine.is_empty() && b.exe.exists());
    let rank = |b: &Installed| (b.engine != "chromium", !b.exe.to_string_lossy().to_lowercase().contains("chrome"), b.name.clone());
    list.sort_by_key(rank);
    let mut seen = std::collections::HashSet::new();
    list.retain(|b| seen.insert(b.exe.to_string_lossy().to_lowercase()));
    if cfg!(not(windows)) {
        // The same browser often has several commands. / У одного браузера часто несколько команд.
        let mut names = std::collections::HashSet::new();
        list.retain(|b| names.insert(b.name.clone()));
    }
    list
}

/// Snap browsers may write only to their own folder. / Браузеры из Snap пишут только в свою папку.
pub fn snap_dir(dir: &Path) -> PathBuf {
    crate::home().join("snap/chromium/common/geoshift").join(dir.file_name().unwrap_or_default())
}

fn write_preferences(dir: &Path, p: &Profile, proxy: bool, app: bool) -> Result<()> {
    let file = dir.join("Default").join("Preferences");
    fs::create_dir_all(file.parent().unwrap())?;
    let mut prefs: Value = fs::read_to_string(&file)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({}));
    let langs = p.languages.join(",");
    prefs["intl"]["accept_languages"] = json!(langs);
    prefs["intl"]["selected_languages"] = json!(langs);
    // With a proxy, WebRTC would otherwise show the real address and mix regions in the run.
    // С прокси WebRTC иначе показал бы настоящий адрес, и регион прогона был бы смешанным.
    prefs["webrtc"]["ip_handling_policy"] =
        json!(if proxy { "disable_non_proxied_udp" } else { "default" });
    if app {
        // Access is granted only while this program is connected. Without it the window gets no location at all.
        // Доступ есть, только пока подключена эта программа. Без неё окно не получит никакого места.
        prefs["profile"]["default_content_setting_values"]["geolocation"] = json!(2);
    }
    fs::write(file, prefs.to_string())?;
    Ok(())
}

impl Browser {
    pub fn launch(opt: &Options, profile: &Profile, first: Fix) -> Result<Self> {
        let exe = opt
            .exe
            .clone()
            .or_else(|| installed().into_iter().find(|b| b.engine == "chromium").map(|b| b.exe))
            .ok_or_else(|| anyhow!("{}", t!("no Chromium-based browser found, pass its path with --browser", "Chrome или Edge не найден, укажите путь через --browser")))?;
        if opt.proxy.as_deref().is_some_and(|p| p.contains('@')) {
            bail!("{}", t!("Chrome does not accept a login and password in the proxy address: use a proxy without authentication or with access by IP", "Chrome не принимает логин и пароль в адресе прокси: нужен прокси без авторизации или с доступом по IP"));
        }
        let dir = if exe.starts_with("/snap") { snap_dir(&opt.data_dir) } else { opt.data_dir.clone() };
        fs::create_dir_all(&dir)?;
        write_preferences(&dir, profile, opt.proxy.is_some(), opt.app.is_some())?;

        let port = TcpListener::bind("127.0.0.1:0")?.local_addr()?.port();
        let mut cmd = Command::new(&exe);
        cmd.arg(format!("--remote-debugging-port={port}"))
            .arg(format!("--user-data-dir={}", dir.display()))
            .arg(format!("--lang={}", profile.locale()))
            .args(["--no-first-run", "--no-default-browser-check"])
            .env("LANGUAGE", profile.locale().replace('-', "_"))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        if let Some(p) = &opt.proxy {
            cmd.arg(format!("--proxy-server={p}"));
        }
        if opt.headless {
            cmd.arg("--headless=new");
        }
        if std::env::var_os("GEOSHIFT_NO_SANDBOX").is_some() {
            cmd.arg("--no-sandbox"); // CI containers only / только для контейнеров CI
        }
        let mut child = cmd
            .arg(opt.app.as_ref().map_or("about:blank".into(), |u| format!("--app={u}")))
            .spawn()
            .with_context(|| t!("could not start {}", "не удалось запустить {}", exe.display()))?;
        let ws = match connect(port, &mut child) {
            Ok(ws) => ws,
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(e);
            }
        };

        let mut b = Browser {
            child,
            ws,
            next_id: 0,
            events: VecDeque::new(),
            sessions: HashMap::new(),
            profile: profile.clone(),
            last: Some(first),
        };
        if !opt.prompt {
            b.call("Browser.grantPermissions", json!({"permissions": ["geolocation"]}), None)?;
        }
        // New tabs, frames and workers wait until the override is applied, then start.
        // Новые вкладки, фреймы и воркеры ждут, пока подмена применится, и только потом стартуют.
        b.call("Target.setAutoAttach", auto_attach(), None)?;
        let end = Instant::now() + Duration::from_secs(10);
        while b.page().is_none() {
            if Instant::now() > end {
                bail!("{}", t!("the browser did not open a tab", "браузер не открыл вкладку"));
            }
            b.pump(Duration::from_millis(100))?;
        }
        Ok(b)
    }

    fn send(&mut self, method: &str, params: Value, session: Option<&str>) -> Result<u64> {
        self.next_id += 1;
        let mut msg = json!({"id": self.next_id, "method": method, "params": params});
        if let Some(s) = session {
            msg["sessionId"] = json!(s);
        }
        self.ws.send(Message::text(msg.to_string())).context(s!("the browser was closed", "браузер закрыт"))?;
        Ok(self.next_id)
    }

    /// One message, or None on timeout. / Одно сообщение или None по тайм-ауту.
    fn read(&mut self, wait: Duration) -> Result<Option<Value>> {
        self.ws.get_mut().set_read_timeout(Some(wait.max(Duration::from_millis(1))))?;
        match self.ws.read() {
            Ok(Message::Text(t)) => Ok(Some(serde_json::from_str(&t)?)),
            Ok(Message::Close(_)) => bail!("{}", t!("the browser was closed", "браузер закрыт")),
            Ok(_) => Ok(None),
            Err(tungstenite::Error::Io(e))
                if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) =>
            {
                Ok(None)
            }
            Err(_) => bail!("{}", t!("the browser was closed", "браузер закрыт")),
        }
    }

    pub fn call(&mut self, method: &str, params: Value, session: Option<&str>) -> Result<Value> {
        let id = self.send(method, params, session)?;
        let end = Instant::now() + Duration::from_secs(45);
        while Instant::now() < end {
            match self.read(Duration::from_millis(200))? {
                Some(m) if m["id"] == id => {
                    if let Some(e) = m["error"]["message"].as_str() {
                        bail!("{method}: {e}");
                    }
                    return Ok(m["result"].clone());
                }
                Some(m) if m["method"].is_string() => self.events.push_back(m),
                _ => {}
            }
            self.handle_events()?;
        }
        bail!("{}", t!("{method}: no answer from the browser", "{method}: браузер не ответил"))
    }

    /// Handles events for `time`. An error means the browser was closed.
    /// Обрабатывает события в течение `time`. Ошибка означает, что браузер закрыт.
    pub fn pump(&mut self, time: Duration) -> Result<()> {
        let end = Instant::now() + time;
        loop {
            self.handle_events()?;
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Ok(());
            }
            if let Some(m) = self.read(left)? {
                if m["method"].is_string() {
                    self.events.push_back(m);
                }
            }
        }
    }

    fn handle_events(&mut self) -> Result<()> {
        while let Some(e) = self.events.pop_front() {
            let p = &e["params"];
            let id = p["sessionId"].as_str().unwrap_or("").to_string();
            match e["method"].as_str().unwrap_or("") {
                "Target.attachedToTarget" => {
                    let kind = p["targetInfo"]["type"].as_str().unwrap_or("").to_string();
                    let target = p["targetInfo"]["targetId"].as_str().unwrap_or("").to_string();
                    self.sessions.insert(id.clone(), Session { kind, target });
                    self.send("Target.setAutoAttach", auto_attach(), Some(&id))?;
                    self.apply_region(&id)?;
                    self.apply_position(&id)?;
                    self.send("Runtime.runIfWaitingForDebugger", json!({}), Some(&id))?;
                }
                "Target.detachedFromTarget" => {
                    self.sessions.remove(&id);
                    // Time zone and locale are per process: closing one tab may clear them for its neighbour, so apply again.
                    // Пояс и локаль действуют на процесс: закрытие одной вкладки
                    // могло снять их у соседней, поэтому применяем заново.
                    for s in self.sessions.keys().cloned().collect::<Vec<_>>() {
                        self.apply_region(&s)?;
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }

    // Answers are not awaited: workers lack some commands, and Chrome rejects a repeat in the same process, keeping the same value.
    // Ответы здесь не ждём: воркеры часть команд не поддерживают, а повтор
    // в том же процессе Chrome отклоняет, оставляя прежнее (то же) значение.
    fn apply_region(&mut self, s: &str) -> Result<()> {
        let (tz, locale) = (self.profile.timezone.clone(), self.profile.locale().to_string());
        self.send("Emulation.setTimezoneOverride", json!({"timezoneId": tz}), Some(s))?;
        self.send("Emulation.setLocaleOverride", json!({"locale": locale}), Some(s))?;
        Ok(())
    }

    fn apply_position(&mut self, s: &str) -> Result<()> {
        if !matches!(self.sessions.get(s).map(|s| s.kind.as_str()), Some("page" | "iframe")) {
            return Ok(());
        }
        let Some(f) = self.last else {
            return self.send("Emulation.setGeolocationOverride", json!({}), Some(s)).map(drop);
        };
        let mut p = json!({
            "latitude": f.point.lat, "longitude": f.point.lon, "accuracy": f.accuracy.max(1.0),
        });
        if let Some(h) = f.heading {
            p["heading"] = json!(h);
            p["speed"] = json!(f.speed_ms);
        }
        self.send("Emulation.setGeolocationOverride", p, Some(s))?;
        Ok(())
    }

    pub fn set_position(&mut self, fix: Fix) -> Result<()> {
        self.last = Some(fix);
        for s in self.sessions.keys().cloned().collect::<Vec<_>>() {
            self.apply_position(&s)?;
        }
        Ok(())
    }

    /// Sites get "position unavailable", never the real place. / Сайты получат «место недоступно», а не настоящее.
    pub fn clear_position(&mut self) -> Result<()> {
        self.last = None;
        let ids: Vec<_> = self.sessions.iter().filter(|(_, s)| s.kind != "worker").map(|(id, _)| id.clone()).collect();
        for s in ids {
            self.send("Emulation.setGeolocationOverride", json!({}), Some(&s))?;
        }
        Ok(())
    }

    pub fn set_profile(&mut self, profile: Profile) -> Result<()> {
        self.profile = profile;
        for s in self.sessions.keys().cloned().collect::<Vec<_>>() {
            self.apply_region(&s)?;
        }
        Ok(())
    }

    pub fn reload(&mut self) -> Result<()> {
        let s = self.page().context(s!("no open tab", "нет открытой вкладки"))?;
        self.call("Page.reload", json!({}), Some(&s)).map(drop)
    }

    pub fn page(&self) -> Option<String> {
        self.sessions.iter().find(|(_, s)| s.kind == "page").map(|(id, _)| id.clone())
    }

    pub fn navigate(&mut self, url: &str) -> Result<()> {
        let s = self.page().context(s!("no open tab", "нет открытой вкладки"))?;
        let r = self.call("Page.navigate", json!({"url": url}), Some(&s))?;
        if let Some(e) = r["errorText"].as_str() {
            bail!("{url}: {e}");
        }
        let _ = self.call("Target.activateTarget", json!({"targetId": self.sessions[&s].target}), None);
        Ok(())
    }

    /// Evaluates an expression (a Promise is fine) and returns its JSON value.
    /// Выполняет выражение (можно Promise) и возвращает JSON-значение.
    pub fn eval(&mut self, expr: &str) -> Result<Value> {
        let s = self.page().context(s!("no open tab", "нет открытой вкладки"))?;
        let r = self.call(
            "Runtime.evaluate",
            json!({"expression": expr, "awaitPromise": true, "returnByValue": true, "userGesture": true}),
            Some(&s),
        )?;
        if r["exceptionDetails"].is_object() {
            bail!("{}", t!("page error: {}", "ошибка на странице: {}", r["exceptionDetails"]["exception"]["description"]));
        }
        Ok(r["result"]["value"].clone())
    }

    pub fn close(mut self) {
        let _ = self.send("Browser.close", json!({}), None);
        let end = Instant::now() + Duration::from_secs(5);
        while Instant::now() < end {
            if matches!(self.child.try_wait(), Ok(Some(_))) {
                return;
            }
            let _ = self.read(Duration::from_millis(50));
            thread::sleep(Duration::from_millis(20));
        }
        // Drop does the rest. / Дальше сработает Drop.
    }
}

impl Drop for Browser {
    fn drop(&mut self) {
        if matches!(self.child.try_wait(), Ok(None)) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

fn auto_attach() -> Value {
    json!({"autoAttach": true, "waitForDebuggerOnStart": true, "flatten": true})
}

fn connect(port: u16, child: &mut Child) -> Result<WebSocket<TcpStream>> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .proxy(None)
        .timeout_global(Some(Duration::from_secs(2)))
        .build()
        .into();
    let end = Instant::now() + Duration::from_secs(30);
    loop {
        if let Ok(mut r) = agent.get(format!("http://127.0.0.1:{port}/json/version")).call() {
            let v: Value = r.body_mut().read_json()?;
            let url = v["webSocketDebuggerUrl"].as_str().context(s!("DevTools returned no address", "DevTools не вернул адрес"))?;
            let stream = TcpStream::connect(("127.0.0.1", port))?;
            stream.set_nodelay(true)?;
            let (ws, _) = tungstenite::client(url, stream).map_err(|e| anyhow!("DevTools: {e}"))?;
            return Ok(ws);
        }
        if let Ok(Some(st)) = child.try_wait() {
            bail!("{}", t!("the browser exited at once ({st}): this test profile may already be open in another window", "браузер сразу завершился ({st}): возможно, этот тестовый профиль уже открыт в другом окне"));
        }
        if Instant::now() > end {
            bail!("{}", t!("the browser did not open the DevTools port (work PCs may forbid it by policy)", "браузер не открыл порт DevTools (на рабочих ПК это бывает запрещено политикой)"));
        }
        thread::sleep(Duration::from_millis(150));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geo::{Place, Point, Resolved};

    #[test]
    fn browser_commands() {
        let exe = |c| command_path(c).to_string_lossy().into_owned();
        assert_eq!(exe(r#""C:\Program Files\Mozilla Firefox\firefox.exe" -url"#), r"C:\Program Files\Mozilla Firefox\firefox.exe");
        assert_eq!(exe(r"C:\Apps\Brave\brave.exe --x"), r"C:\Apps\Brave\brave.exe");
        assert_eq!(engine(Path::new("/x/librewolf.exe")), "mozilla");
        assert_eq!(engine(Path::new("/x/iexplore.exe")), "");
    }

    /// Needs Chrome installed: cargo test -- --ignored
    /// Нужен установленный Chrome: cargo test -- --ignored
    #[test]
    #[ignore]
    fn new_tabs_and_movement() {
        let at = |lat: f64| Fix { point: Point { lat, lon: 13.4 }, accuracy: 10.0, speed_ms: 5.0, heading: Some(0.0) };
        let place = Place { lang: Some("de-DE,de".into()), ..Default::default() };
        let r = Resolved { point: at(52.5).point, line: vec![], offset_m: 0.0, country_code: "DE".into(), label: String::new() };
        let dir = std::env::temp_dir().join(format!("geoshift-test-{}", std::process::id()));
        let opt = Options { exe: None, data_dir: dir.clone(), proxy: None, headless: true, prompt: false, app: None };
        let mut b = Browser::launch(&opt, &Profile::new(&place, &r), at(52.5)).unwrap();

        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/", l.local_addr().unwrap());
        thread::spawn(move || {
            for mut s in l.incoming().flatten() {
                use std::io::{Read, Write};
                let _ = s.read(&mut [0u8; 4096]);
                let _ = s.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok");
            }
        });
        b.navigate(&url).unwrap();
        b.pump(Duration::from_secs(1)).unwrap();
        b.eval("window.seen=[]; navigator.geolocation.watchPosition(p => seen.push([p.coords.latitude, p.coords.speed])); 0").unwrap();
        for i in 1..=3 {
            b.pump(Duration::from_millis(700)).unwrap();
            b.set_position(at(52.5 + i as f64 / 1000.0)).unwrap();
        }
        b.pump(Duration::from_millis(700)).unwrap();
        let seen = b.eval("seen").unwrap();
        assert_eq!(seen.as_array().unwrap().last().unwrap(), &json!([52.503, 5]), "{seen}");

        // A second tab of the same site, then close the first.
        // Вторая вкладка того же сайта, затем закрываем первую.
        let first = b.page().unwrap();
        b.eval("window.open(location.href); 0").unwrap();
        b.pump(Duration::from_secs(2)).unwrap();
        let target = b.sessions[&first].target.clone();
        b.call("Target.closeTarget", json!({"targetId": target}), None).unwrap();
        b.pump(Duration::from_secs(1)).unwrap();
        assert_ne!(b.page().unwrap(), first);
        let v = b.eval("[Intl.DateTimeFormat().resolvedOptions().timeZone, new Date(2026,0,1).getTimezoneOffset()]").unwrap();
        assert_eq!(v, json!(["Europe/Berlin", -60]));
        let g = b.eval("new Promise(ok => navigator.geolocation.getCurrentPosition(p => ok(p.coords.latitude), e => ok(e.message)))").unwrap();
        assert_eq!(g, json!(52.503));
        b.close();
        let _ = fs::remove_dir_all(dir);
    }
}
