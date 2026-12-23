//! Capsules: each app runs in its own isolated environment with its own place.
//! Nothing is changed inside other programs. A Linux program gets its own location service. A web app gets a separate browser profile and window;
//! an Android app gets a separate emulator, positioned with the emulator's own command.
//! Капсулы: каждое приложение работает в своём изолированном окружении со своим местом.
//! Внутри чужих программ ничего не меняется. Программа Linux получает свою службу геолокации. Веб-приложение получает отдельный профиль и окно браузера,
//! Android-приложение — отдельный эмулятор, которому место задаёт его же штатная команда.

use crate::{
    browser::{Browser, Options},
    profile::Profile,
    track::Fix,
};
use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::{
    path::PathBuf,
    process::{Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    thread,
    time::Duration,
};

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Web,
    Android,
    /// iOS Simulator on a Mac / iOS Simulator на Mac
    Simulator,
    /// A connected iPhone in developer mode / Подключённый iPhone в режиме разработчика
    Iphone,
    /// An installed Linux program that asks GeoClue / Установленная программа Linux, которая спрашивает GeoClue
    Program,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Config {
    #[serde(default)]
    pub id: String,
    pub name: String,
    pub kind: Kind,
    /// Web address, or emulator name such as emulator-5554. / Адрес сайта или имя эмулятора.
    pub target: String,
    pub place: String,
    #[serde(default)]
    pub proxy: String,
}

impl Config {
    pub fn check(&mut self) -> Result<()> {
        self.name = self.name.trim().chars().take(60).collect();
        self.target = self.target.trim().into();
        self.proxy = self.proxy.trim().into();
        if self.name.is_empty() {
            bail!("{}", s!("give the capsule a name", "дайте капсуле название"));
        }
        match self.kind {
            Kind::Web => {
                if !self.target.contains("://") {
                    self.target = format!("https://{}", self.target);
                }
                let host = self.target.strip_prefix("https://").or(self.target.strip_prefix("http://"));
                if host.is_none_or(|h| h.is_empty() || h.starts_with('/')) || self.target.contains(char::is_whitespace) {
                    bail!("{}", s!("an http or https address is needed", "нужен адрес http или https"));
                }
                let scheme = ["http://", "https://", "socks5://", "socks4://"];
                if !self.proxy.is_empty() && !scheme.iter().any(|s| self.proxy.starts_with(s)) {
                    bail!("{}", s!("write the proxy as http://host:port or socks5://host:port", "прокси пишется как http://host:port или socks5://host:port"));
                }
            }
            // Real phones are not touched: `emu` works only for emulators.
            // Настоящие телефоны не трогаем: `emu` работает только для эмуляторов.
            Kind::Android if !is_emulator(&self.target) => {
                bail!("{}", s!("choose a running emulator, for example emulator-5554", "выберите запущенный эмулятор, например emulator-5554"))
            }
            Kind::Program if words(&self.target).is_none_or(|w| w.is_empty()) => {
                bail!("{}", s!("enter a command, for example gnome-maps", "укажите команду, например gnome-maps"))
            }
            Kind::Simulator | Kind::Iphone if !is_udid(&self.target) => {
                bail!("{}", s!("choose a device from the list", "выберите устройство из списка"))
            }
            _ => self.proxy.clear(),
        }
        Ok(())
    }
}

fn is_emulator(s: &str) -> bool {
    s.strip_prefix("emulator-").is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

fn is_udid(s: &str) -> bool {
    (24..=40).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-') && !s.starts_with('-')
}

/// Place right now: revision, profile and point. None means the override is off.
/// Место сейчас: версия, профиль и точка. None — подмена выключена.
pub type Source = Box<dyn Fn() -> Option<(u64, Profile, Fix)> + Send>;

#[derive(Clone, Default)]
pub struct Handle {
    pub stop: Arc<AtomicBool>,
    pub running: Arc<AtomicBool>,
    pub status: Arc<Mutex<String>>,
}

impl Handle {
    fn say(&self, text: impl Into<String>) {
        *self.status.lock().unwrap() = text.into();
    }

    /// Waits for the capsule to close. / Ждёт закрытия капсулы.
    pub fn wait(&self) -> bool {
        for _ in 0..100 {
            if !self.running.load(Ordering::Relaxed) {
                return true;
            }
            thread::sleep(Duration::from_millis(100));
        }
        false
    }
}

pub fn start(c: Config, dir: PathBuf, source: Source, h: Handle) -> Result<()> {
    if h.running.swap(true, Ordering::Relaxed) {
        bail!("{}", s!("this capsule is already running", "эта капсула уже запущена"));
    }
    h.stop.store(false, Ordering::Relaxed);
    h.say(s!("starting", "запускается"));
    thread::spawn(move || {
        let result = match c.kind {
            Kind::Web => web(&c, dir, &source, &h),
            Kind::Android => android(&c, &source, &h),
            Kind::Simulator => simulator(&c, &source, &h),
            Kind::Iphone => iphone(&c, &source, &h),
            Kind::Program => program(&c, &dir, &source, &h),
        };
        h.say(match result {
            Ok(()) => String::new(),
            Err(e) => format!("{e:#}"),
        });
        h.running.store(false, Ordering::Relaxed);
    });
    Ok(())
}

fn web(c: &Config, dir: PathBuf, source: &Source, h: &Handle) -> Result<()> {
    let off = || s!("turn the override on first", "сначала включите подмену");
    let (mut rev, profile, fix) = source().with_context(off)?;
    let opt = Options {
        exe: None,
        data_dir: dir,
        proxy: Some(c.proxy.clone()).filter(|p| !p.is_empty()),
        headless: false,
        prompt: false,
        app: Some(c.target.clone()),
    };
    let mut b = Browser::launch(&opt, &profile, fix)?;
    // The page began loading before the override: load it again.
    // Страница начала загружаться до подмены: загружаем её заново.
    b.reload()?;
    while !h.stop.load(Ordering::Relaxed) {
        let step = match source() {
            Some((r, p, fix)) => {
                h.say(s!("running", "работает"));
                if r != rev {
                    rev = r;
                    b.set_profile(p)?;
                }
                b.set_position(fix)
            }
            None => {
                h.say(s!("running, location unavailable", "работает, место недоступно"));
                b.clear_position()
            }
        };
        if step.and_then(|_| b.pump(Duration::from_secs(1))).is_err() {
            return Ok(()); // the window was closed / окно закрыли
        }
    }
    b.close();
    Ok(())
}

fn adb() -> Result<PathBuf> {
    let name = if cfg!(windows) { "adb.exe" } else { "adb" };
    let mut dirs: Vec<PathBuf> = ["ANDROID_HOME", "ANDROID_SDK_ROOT"]
        .iter()
        .filter_map(std::env::var_os)
        .map(|r| PathBuf::from(r).join("platform-tools"))
        .collect();
    dirs.push(crate::home().join("Library/Android/sdk/platform-tools"));
    dirs.push(crate::home().join("Android/Sdk/platform-tools"));
    if let Some(l) = std::env::var_os("LOCALAPPDATA") {
        dirs.push(PathBuf::from(l).join("Android").join("Sdk").join("platform-tools"));
    }
    dirs.extend(std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()));
    dirs.into_iter()
        .map(|d| d.join(name))
        .find(|p| p.exists())
        .context(s!("adb not found: install Android Studio or its platform-tools", "adb не найден: установите Android Studio или её platform-tools"))
}

fn run_adb(args: &[&str]) -> Result<String> {
    let mut cmd = Command::new(adb()?);
    cmd.args(args).stdin(Stdio::null());
    let out = cmd.output().context("adb")?;
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    if !out.status.success() || text.contains("KO:") {
        bail!("adb: {}{}", text.trim(), String::from_utf8_lossy(&out.stderr).trim());
    }
    Ok(text)
}

/// Devices for the panel: id and name. / Устройства для панели: id и имя.
pub fn devices(kind: &str) -> Result<Vec<(String, String)>> {
    match kind {
        "android" => Ok(parse_devices(&run_adb(&["devices"])?).into_iter().map(|d| (d.clone(), d)).collect()),
        "program" => Ok(programs()),
        "simulator" => {
            let hint = s!("the iOS Simulator needs a Mac with Xcode", "для iOS Simulator нужен Mac с Xcode");
            parse_simulators(&run("xcrun", &["simctl", "list", "devices", "booted", "-j"]).context(hint)?)
        }
        _ => {
            let hint = s!("pymobiledevice3 not found: pip install pymobiledevice3", "pymobiledevice3 не найден: pip install pymobiledevice3");
            parse_iphones(&run("pymobiledevice3", &["usbmux", "list"]).context(hint)?)
        }
    }
}

fn run(program: &str, args: &[&str]) -> Result<String> {
    let out = Command::new(program).args(args).stdin(Stdio::null()).output().with_context(|| program.to_string())?;
    if !out.status.success() {
        let text = String::from_utf8_lossy(&out.stderr);
        bail!("{program}: {}", text.trim().lines().last().unwrap_or(""));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

fn parse_simulators(text: &str) -> Result<Vec<(String, String)>> {
    let v: serde_json::Value = serde_json::from_str(text)?;
    let all = v["devices"].as_object().into_iter().flat_map(|m| m.values()).filter_map(|l| l.as_array()).flatten();
    Ok(all.filter_map(|d| Some((d["udid"].as_str()?.into(), d["name"].as_str()?.into()))).collect())
}

fn parse_iphones(text: &str) -> Result<Vec<(String, String)>> {
    let v: Vec<serde_json::Value> = serde_json::from_str(text)?;
    let mut list: Vec<(String, String)> = v
        .iter()
        .filter_map(|d| Some((d["Identifier"].as_str()?.into(), d["DeviceName"].as_str().unwrap_or("iPhone").into())))
        .collect();
    list.dedup(); // USB and Wi-Fi / USB и Wi-Fi
    Ok(list)
}

fn parse_devices(text: &str) -> Vec<String> {
    text.lines()
        .filter_map(|l| l.split_once('\t'))
        .filter(|(id, st)| is_emulator(id) && st.trim() == "device")
        .map(|(id, _)| id.to_string())
        .collect()
}

fn android(c: &Config, source: &Source, h: &Handle) -> Result<()> {
    while !h.stop.load(Ordering::Relaxed) {
        match source() {
            Some((_, _, f)) => {
                // Longitude goes first in this command. / В этой команде сначала долгота.
                let (lon, lat) = (format!("{:.7}", f.point.lon), format!("{:.7}", f.point.lat));
                run_adb(&["-s", &c.target, "emu", "geo", "fix", &lon, &lat])?;
                h.say(s!("running", "работает"));
            }
            // The emulator keeps its last simulated point. / Эмулятор держит последнюю заданную точку.
            None => h.say(s!("paused", "на паузе")),
        }
        thread::sleep(Duration::from_secs(1));
    }
    Ok(())
}

fn simulator(c: &Config, source: &Source, h: &Handle) -> Result<()> {
    let clear = || run("xcrun", &["simctl", "location", &c.target, "clear"]);
    while !h.stop.load(Ordering::Relaxed) {
        match source() {
            Some((_, _, f)) => {
                let at = format!("{:.7},{:.7}", f.point.lat, f.point.lon);
                run("xcrun", &["simctl", "location", &c.target, "set", &at])?;
                h.say(s!("running", "работает"));
            }
            None => {
                clear()?;
                h.say(s!("paused", "на паузе"));
            }
        }
        thread::sleep(Duration::from_secs(1));
    }
    clear().map(drop)
}

/// Splits a command as a shell would, but runs no shell. / Делит команду на части, как оболочка, но без самой оболочки.
fn words(text: &str) -> Option<Vec<String>> {
    let (mut all, mut word, mut quote, mut begun) = (vec![], String::new(), None, false);
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match (c, quote) {
            (c, Some(q)) if c == q => quote = None,
            ('\\', None | Some('"')) => word.push(chars.next()?),
            (c, Some(_)) => word.push(c),
            ('"' | '\'', None) => (quote, begun) = (Some(c), true),
            (c, None) if c.is_whitespace() => {
                if begun || !word.is_empty() {
                    all.push(std::mem::take(&mut word));
                }
                begun = false;
            }
            (c, None) => word.push(c),
        }
    }
    if begun || !word.is_empty() {
        all.push(word);
    }
    quote.is_none().then_some(all)
}

/// Installed programs from the application menu: command and name. / Программы из меню приложений: команда и название.
fn programs() -> Vec<(String, String)> {
    let dirs = ["/usr/share/applications".into(), "/usr/local/share/applications".into(), crate::home().join(".local/share/applications")];
    let files = dirs.iter().filter_map(|d: &PathBuf| std::fs::read_dir(d).ok()).flatten().flatten();
    let mut list: Vec<_> = files.filter_map(|f| parse_entry(&std::fs::read_to_string(f.path()).ok()?)).collect();
    list.sort_by_key(|(_, name)| name.to_lowercase());
    list.dedup();
    list
}

fn parse_entry(text: &str) -> Option<(String, String)> {
    let main = text.split("\n[").next()?;
    let get = |key: &str| main.lines().find_map(|l| l.strip_prefix(key)?.strip_prefix('='));
    // Flatpak and Snap programs reach the location service in their own way. / Программы Flatpak и Snap обращаются к службе места по-своему.
    let exec = get("Exec").filter(|e| !["flatpak ", "/snap/", "/snap run"].iter().any(|x| e.contains(x)))?;
    if get("NoDisplay") == Some("true") || get("Terminal") == Some("true") {
        return None;
    }
    let command: Vec<_> = exec.split(' ').filter(|w| !(w.len() == 2 && w.starts_with('%'))).collect();
    Some((command.join(" ").trim().into(), get("Name")?.into()))
}

#[cfg(not(target_os = "linux"))]
fn program(_: &Config, _: &std::path::Path, _: &Source, _: &Handle) -> Result<()> {
    bail!("{}", s!("works only on Linux", "работает только в Linux"))
}

#[cfg(target_os = "linux")]
fn program(c: &Config, dir: &std::path::Path, source: &Source, h: &Handle) -> Result<()> {
    use std::os::unix::process::CommandExt;
    let (_, profile, fix) = source().context(s!("turn the override on first", "сначала включите подмену"))?;
    let service = crate::geoclue::Service::start(dir)?;
    service.set(Some(fix))?;
    let line = words(&c.target).unwrap_or_default();
    let (name, args) = line.split_first().context(s!("no command", "нет команды"))?;
    let mut child = Command::new(name)
        .args(args)
        .env("DBUS_SYSTEM_BUS_ADDRESS", &service.address)
        .env("TZ", &profile.timezone)
        .stdin(Stdio::null())
        .process_group(0)
        .spawn()
        .with_context(|| t!("could not start {name}", "{name} не запускается"))?;
    let group = -(child.id() as i32);
    let started = std::time::Instant::now();
    // The first process may only launch others, so watch its whole group.
    // Первый процесс может лишь запустить другие, поэтому следим за всей его группой.
    // SAFETY: a plain system call; signal 0 only checks that the group exists. / SAFETY: обычный системный вызов; сигнал 0 лишь проверяет группу.
    let signal = |n| unsafe { libc::kill(group, n) } == 0;
    let mut quick = false;
    while !h.stop.load(Ordering::Relaxed) {
        let left = child.try_wait()?;
        if left.is_some() && !signal(0) {
            quick = started.elapsed().as_secs() < 5 && !service.asked();
            break;
        }
        let at = source().map(|(_, _, f)| f);
        service.set(at)?;
        h.say(match (at.is_some(), service.asked()) {
            (false, _) => s!("running, location unavailable", "работает, место недоступно"),
            (_, true) => s!("running, asked for the location", "работает, место запросила"),
            _ => s!("running, has not asked for the location yet", "работает, место ещё не спрашивала"),
        });
        thread::sleep(Duration::from_secs(1));
    }
    signal(libc::SIGTERM);
    for _ in 0..30 {
        let _ = child.try_wait();
        if !signal(0) {
            break;
        }
        thread::sleep(Duration::from_millis(100));
    }
    signal(libc::SIGKILL);
    let _ = child.wait();
    if quick {
        // An already open copy takes over the window and keeps the real service.
        // Уже открытая копия забирает окно себе и остаётся с настоящей службой.
        bail!("{}", s!("the program closed at once: close its other windows and start again", "программа сразу закрылась: закройте её остальные окна и запустите снова"));
    }
    Ok(())
}

/// Uses Apple's developer service, the one behind Xcode's location menu. The point holds while the tool runs.
/// Служба Apple для разработчиков, та же, что у меню места в Xcode. Точка держится, пока работает инструмент.
fn iphone(c: &Config, source: &Source, h: &Handle) -> Result<()> {
    const TOOL: &str = "pymobiledevice3";
    let mut child: Option<std::process::Child> = None;
    let mut at = None;
    let mut result = Ok(());
    while !h.stop.load(Ordering::Relaxed) {
        let now = source().map(|(_, _, f)| f.point);
        let moved = match (at, now) {
            (Some(a), Some(b)) => crate::geo::distance(a, b) > 20.0,
            (a, b) => a != b,
        };
        if moved {
            end(&mut child);
            at = now;
            if let Some(p) = now {
                let (lat, lon) = (format!("{:.7}", p.lat), format!("{:.7}", p.lon));
                let args = ["developer", "dvt", "simulate-location", "set", "--tunnel", &c.target, "--", &lat, &lon];
                // An open stdin keeps the tool waiting. / Открытый ввод удерживает инструмент в работе.
                let run = Command::new(TOOL).args(args).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn();
                child = Some(run.context(TOOL)?);
            }
        }
        h.say(if now.is_some() { s!("running", "работает") } else { s!("paused", "на паузе") });
        thread::sleep(Duration::from_secs(1));
        if let Some(Ok(Some(st))) = child.as_mut().map(|c| c.try_wait()) {
            let mut text = String::new();
            if let Some(mut e) = child.take().and_then(|c| c.stderr) {
                let _ = std::io::Read::read_to_string(&mut e, &mut text);
            }
            if !st.success() {
                let why = text.trim().lines().last().unwrap_or("").to_string();
                result = Err(anyhow::anyhow!("{}", t!(
                    "the iPhone did not accept the place: turn on Developer Mode and run \"sudo pymobiledevice3 remote tunneld\". {why}",
                    "iPhone не принял место: включите режим разработчика и запустите «sudo pymobiledevice3 remote tunneld». {why}"
                )));
                break;
            }
        }
    }
    end(&mut child);
    let _ = run(TOOL, &["developer", "dvt", "simulate-location", "clear", "--tunnel", &c.target]);
    result
}

fn end(child: &mut Option<std::process::Child>) {
    if let Some(mut c) = child.take() {
        let _ = c.kill();
        let _ = c.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(kind: Kind, target: &str, proxy: &str) -> Config {
        Config { id: String::new(), name: " App ".into(), kind, target: target.into(), place: "main".into(), proxy: proxy.into() }
    }

    #[test]
    fn settings_are_checked() {
        let mut c = config(Kind::Web, " web.telegram.org ", "socks5://127.0.0.1:1080");
        c.check().unwrap();
        assert_eq!((c.name.as_str(), c.target.as_str()), ("App", "https://web.telegram.org"));
        for (k, t, p) in [
            (Kind::Web, "file:///C:/x", ""),
            (Kind::Web, "", ""),
            (Kind::Web, "a.com --flag", ""),
            (Kind::Web, "a.com", "1.2.3.4:80"),
            (Kind::Android, "R58M123ABC", ""),
            (Kind::Android, "emulator-", ""),
        ] {
            assert!(config(k, t, p).check().is_err(), "{t} {p}");
        }
        config(Kind::Android, "emulator-5554", "").check().unwrap();
    }

    #[test]
    fn commands_are_split_without_a_shell() {
        assert_eq!(words(r#"env A="b c" 'd e' f\ g ''"#).unwrap(), ["env", "A=b c", "d e", "f g", ""]);
        assert_eq!(words("a; rm $(x)").unwrap(), ["a;", "rm", "$(x)"]);
        assert!(words("a 'b").is_none());
        assert!(config(Kind::Program, " ", "").check().is_err());
        let entry = "[Desktop Entry]\nName=Maps\nExec=gnome-maps %U\n[Desktop Action x]\nExec=other\n";
        assert_eq!(parse_entry(entry), Some(("gnome-maps".into(), "Maps".into())));
        assert_eq!(parse_entry("[Desktop Entry]\nName=X\nExec=/usr/bin/flatpak run x\n"), None);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn two_programs_get_two_places() {
        use crate::{geo::Point, geoclue::Service};
        let dir = std::env::temp_dir().join(format!("geoshift-bus-{}", std::process::id()));
        let fix = |lat| Fix { point: Point { lat, lon: 13.4 }, accuracy: 15.0, speed_ms: 0.0, heading: None };
        let ask = |s: &Service, lat| -> f64 {
            let c = zbus::blocking::connection::Builder::address(s.address.as_str()).unwrap().build().unwrap();
            let name = "org.freedesktop.GeoClue2";
            let m = zbus::blocking::Proxy::new(&c, name, "/org/freedesktop/GeoClue2/Manager", "org.freedesktop.GeoClue2.Manager").unwrap();
            let path: zbus::zvariant::OwnedObjectPath = m.call("GetClient", &()).unwrap();
            assert_eq!(path, m.call::<_, _, zbus::zvariant::OwnedObjectPath>("GetClient", &()).unwrap());
            let p = zbus::blocking::Proxy::new(&c, name, path, "org.freedesktop.GeoClue2.Client").unwrap();
            p.set_property("DesktopId", "test").unwrap();
            p.call::<_, _, ()>("Start", &()).unwrap();
            s.set(Some(fix(lat))).unwrap();
            let at: zbus::zvariant::OwnedObjectPath = p.get_property("Location").unwrap();
            zbus::blocking::Proxy::new(&c, name, at, "org.freedesktop.GeoClue2.Location").unwrap().get_property("Latitude").unwrap()
        };
        let (a, b) = (Service::start(&dir).unwrap(), Service::start(&dir).unwrap());
        assert_ne!(a.address, b.address);
        assert_eq!((ask(&a, 52.5), ask(&b, 35.6)), (52.5, 35.6));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn apple_devices_are_listed() {
        let sim = r#"{"devices":{"iOS-26":[{"udid":"3F2504E0-4F89-11D3-9A0C-0305E82C3301","name":"iPhone 17","state":"Booted"}],"tvOS":[]}}"#;
        assert_eq!(parse_simulators(sim).unwrap()[0].1, "iPhone 17");
        let phone = r#"[{"Identifier":"00008110-001A2B3C4D5E801E","DeviceName":"My iPhone","ConnectionType":"USB"},{"Identifier":"00008110-001A2B3C4D5E801E","DeviceName":"My iPhone","ConnectionType":"Network"}]"#;
        let list = parse_iphones(phone).unwrap();
        assert_eq!(list.len(), 1);
        config(Kind::Iphone, &list[0].0, "").check().unwrap();
        assert!(config(Kind::Iphone, "--help", "").check().is_err());
    }

    #[test]
    fn only_ready_emulators_are_listed() {
        let text = "List of devices attached\nemulator-5554\tdevice\nR58M123\tdevice\nemulator-5556\toffline\n\n";
        assert_eq!(parse_devices(text), ["emulator-5554"]);
    }
}
