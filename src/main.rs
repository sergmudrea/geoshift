#[macro_use]
mod lang;
#[cfg(windows)]
mod access;
mod browser;
mod capsule;
mod elevate;
mod check;
mod front;
mod geo;
#[cfg(target_os = "linux")]
mod geoclue;
mod mozilla;
mod nmea;
mod profile;
mod route;
#[cfg(windows)]
mod system;
#[cfg(target_os = "linux")]
#[path = "system_linux.rs"]
mod system;
mod track;
mod ui;
mod web;

use anyhow::{bail, Context, Result};
use clap::{Args, Parser, Subcommand};
use geo::{Geocoder, Place, Resolved};
use profile::Profile;
use std::{
    fs,
    io::{self, Write},
    net::TcpListener,
    path::PathBuf,
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::Duration,
};
use time::OffsetDateTime;
use track::{Rng, Track};

static STOP: AtomicBool = AtomicBool::new(false);

/// Location simulator for testing. Opens the control panel when run without a command. / Симулятор местоположения для тестирования. Без команды открывает панель управления в браузере.
#[derive(Parser)]
#[command(version, about)]
struct Cli {
    #[command(subcommand)]
    cmd: Option<Cmd>,
}

#[derive(Subcommand)]
enum Cmd {
    /// Control panel; the override runs in your main browser through an extension / Панель управления; подмена работает в основном браузере через расширение
    Ui {
        /// Do not open the panel in a browser / Не открывать панель в браузере
        #[arg(long)]
        no_open: bool,
        /// Nominatim-compatible geocoding server / Сервер геокодирования, совместимый с Nominatim
        #[arg(long, default_value = geo::DEFAULT_GEOCODER)]
        geocoder: String,
    },
    #[command(hide = true)]
    RouteHelper { engine: PathBuf, dir: PathBuf },
    /// Open a separate Chrome/Edge profile with the given place, time zone and language / Открыть отдельный профиль Chrome/Edge с заданным местом, часовым поясом и языком
    Browser {
        #[command(flatten)]
        run: Run,
        #[command(flatten)]
        web: Web,
        /// Page to open / Какую страницу открыть
        #[arg(long, default_value = "about:blank")]
        url: String,
        /// Do not grant location access in advance: the site asks / Не давать доступ к геолокации заранее: сайт спросит сам
        #[arg(long)]
        prompt: bool,
    },
    /// Check that a site sees the given region in every context / Проверить, что сайт видит именно заданный регион во всех контекстах
    Check {
        #[command(flatten)]
        run: Run,
        #[command(flatten)]
        web: Web,
        /// Also compare the country by IP (asks ipinfo.io) / Сверить и страну по IP (запрос к ipinfo.io)
        #[arg(long)]
        ip: bool,
    },
    /// Run the check for every scenario in a TOML file / Прогнать проверку по всем сценариям из файла TOML
    Batch {
        file: PathBuf,
        #[command(flatten)]
        common: Common,
        #[command(flatten)]
        web: Web,
        #[arg(long)]
        ip: bool,
        /// Open this page in every scenario and save a screenshot / Открыть эту страницу в каждом сценарии и сохранить снимок
        #[arg(long)]
        url: Option<String>,
        /// Screenshot folder / Папка для снимков
        #[arg(long, default_value = "shots")]
        out: PathBuf,
    },
    /// Virtual GPS: NMEA stream to a COM port or over TCP / Виртуальный GPS: поток NMEA в COM-порт или по TCP
    Nmea {
        #[command(flatten)]
        run: Run,
        /// COM port, e.g. COM5 / COM-порт, напр. COM5
        #[arg(long, required_unless_present = "tcp")]
        port: Option<String>,
        #[arg(long, default_value_t = 9600)]
        baud: u32,
        /// TCP server address, e.g. 127.0.0.1:10110 / Адрес TCP-сервера, напр. 127.0.0.1:10110
        #[arg(long, conflicts_with = "port")]
        tcp: Option<String>,
    },
    /// Write a GPX track / Записать трек в GPX
    Gpx {
        #[command(flatten)]
        run: Run,
        #[arg(long, default_value = "track.gpx")]
        out: PathBuf,
        /// Duration, seconds / Длительность, секунды
        #[arg(long, default_value_t = 600, value_parser = clap::value_parser!(u32).range(1..=86_400))]
        seconds: u32,
    },
    /// System location and/or time zone on Windows and Linux (until Ctrl+C) / Системная геолокация и часовой пояс в Windows и Linux (до Ctrl+C)
    System {
        #[command(flatten)]
        run: Run,
        /// Also change the system time zone (restored on exit) / Сменить и системный часовой пояс (вернётся при выходе)
        #[arg(long)]
        set_timezone: bool,
        /// Time zone only, no location / Только часовой пояс, без геолокации
        #[arg(long, requires = "set_timezone")]
        timezone_only: bool,
        /// Follow the current place of the running panel / Следовать за текущим местом запущенной панели
        #[arg(long)]
        panel: bool,
    },
    /// Restore the time zone if the window was closed without Ctrl+C / Вернуть прежний часовой пояс, если окно закрыли без Ctrl+C
    Restore,
    /// Print the resolved point and profile as JSON / Показать найденную точку и профиль в JSON
    Resolve {
        #[command(flatten)]
        run: Run,
    },
}

#[derive(Args, Clone)]
struct Common {
    /// Speed along the street, km/h (0 stands still) / Скорость движения вдоль улицы, км/ч (0 — стоим на месте)
    #[arg(long, default_value_t = 0.0)]
    speed: f64,
    /// Accuracy, metres: drift radius. 0 turns noise off / Точность, метры: радиус дрейфа. 0 — без шума
    #[arg(long, default_value_t = 15.0)]
    accuracy: f64,
    /// Number for repeatable runs / Число для повторяемых прогонов
    #[arg(long)]
    seed: Option<u64>,
    /// Nominatim-compatible geocoding server / Сервер геокодирования, совместимый с Nominatim
    #[arg(long, default_value = geo::DEFAULT_GEOCODER)]
    geocoder: String,
}

#[derive(Args, Clone)]
struct Run {
    #[command(flatten)]
    place: Place,
    #[command(flatten)]
    common: Common,
}

#[derive(Args, Clone, Default)]
struct Web {
    /// Proxy in the target country: http://host:port or socks5://host:port / Прокси в нужной стране: http://host:port или socks5://host:port
    #[arg(long)]
    proxy: Option<String>,
    /// Path to chrome.exe, msedge.exe or another Chromium browser / Путь к chrome.exe или msedge.exe
    #[arg(long)]
    browser: Option<PathBuf>,
}

fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(std::env::temp_dir)
}

fn data_dir() -> PathBuf {
    let var = |n: &str| std::env::var_os(n).filter(|v| !v.is_empty()).map(PathBuf::from);
    let root = var("LOCALAPPDATA").unwrap_or_else(|| {
        if cfg!(target_os = "macos") {
            home().join("Library/Application Support")
        } else {
            var("XDG_DATA_HOME").unwrap_or_else(|| home().join(".local/share"))
        }
    });
    root.join("geoshift")
}

fn prepare(place: &Place, c: &Common) -> Result<(Resolved, Profile, Track)> {
    if !(0.0..=1000.0).contains(&c.speed) || !(0.0..=10_000.0).contains(&c.accuracy) {
        bail!("{}", t!("--speed must be 0-1000 km/h, --accuracy 0-10000 m", "--speed должна быть 0–1000 км/ч, --accuracy 0–10000 м"));
    }
    let seed = c.seed.unwrap_or_else(|| OffsetDateTime::now_utc().unix_timestamp_nanos() as u64);
    let coder = Geocoder { base: c.geocoder.clone(), cache: Some(data_dir().join("cache")) };
    let r = coder.resolve(place, Rng::new(seed).unit())?;
    let p = Profile::new(place, &r);
    if c.speed > 0.0 && r.line.is_empty() {
        eprintln!("{}", t!("Warning: no street line, so there will be no movement. Set --street.", "Внимание: линия улицы неизвестна, движения не будет. Задайте --street."));
    }
    if c.seed.is_none() {
        eprintln!("{}", t!("seed: {seed} (pass --seed {seed} to repeat this run)", "seed: {seed} (передайте --seed {seed}, чтобы повторить прогон)"));
    }
    let t = Track::new(&r, c.speed, c.accuracy, seed);
    Ok((r, p, t))
}

fn describe(p: &Profile) {
    println!("{}", t!("Place:     {}", "Место:   {}", p.label));
    println!("{}", t!("Point:     {:.6}, {:.6}", "Точка:   {:.6}, {:.6}", p.point.lat, p.point.lon));
    println!("{}", t!("Time zone: {}", "Пояс:    {}", p.timezone));
    println!("{}", t!("Languages: {}", "Языки:   {}", p.languages.join(", ")));
}

fn options(web: &Web, dir: PathBuf, headless: bool, prompt: bool) -> browser::Options {
    browser::Options { exe: web.browser.clone(), data_dir: dir, proxy: web.proxy.clone(), headless, prompt, app: None }
}

/// A separate temporary profile per check, removed afterwards. / Отдельный временный профиль на каждую проверку; удаляется после неё.
fn run_check(p: &Profile, t: &mut Track, web: &Web, ip: bool, shot: Option<(&str, &std::path::Path)>) -> Result<bool> {
    let id = OffsetDateTime::now_utc().unix_timestamp_nanos();
    let dir = data_dir().join(format!("check-{}-{id}", std::process::id()));
    let res = check::run(&options(web, dir.clone(), true, false), p, t.next(1.0), ip, shot);
    for _ in 0..10 {
        if fs::remove_dir_all(&dir).is_ok() {
            break;
        }
        thread::sleep(Duration::from_millis(200));
    }
    let mut all = true;
    for l in res? {
        let mark = match l.ok {
            Some(true) => "OK  ",
            Some(false) => "FAIL",
            None => "INFO",
        };
        all &= l.ok != Some(false);
        println!("  {mark}  {:<32} {}", l.name, l.detail);
    }
    if !ip {
        println!("{}", t!("  INFO  Country by IP                    not checked (use --ip)", "  INFO  Страна по IP                     не проверялась (флаг --ip)"));
    }
    Ok(all)
}

fn open_browser(place: &Place, c: &Common, web: &Web, url: &str, prompt: bool) -> Result<()> {
    let (_, p, mut t) = prepare(place, c)?;
    describe(&p);
    let mut b = browser::Browser::launch(&options(web, data_dir().join("browser"), false, prompt), &p, t.next(1.0))?;
    if url != "about:blank" {
        if let Err(e) = b.navigate(url) {
            eprintln!("{}", t!("Could not open: {e}. You can type the address in the browser.", "Не открылось: {e}. Адрес можно ввести в самом браузере."));
        }
    }
    if web.proxy.is_none() {
        println!("{}", t!("Your IP address does not change: sites see your real country. Use --proxy for another one.", "IP-адрес не меняется: сайт увидит вашу настоящую страну. Для другой нужен --proxy."));
    }
    println!("{}", t!("The browser is running. Close it or press Ctrl+C here.", "Браузер работает. Закройте его или нажмите Ctrl+C здесь."));
    while !STOP.load(Ordering::Relaxed) {
        if b.pump(Duration::from_secs(1)).and_then(|_| b.set_position(t.next(1.0))).is_err() {
            return Ok(()); // the user closed the browser / пользователь закрыл браузер
        }
    }
    b.close();
    Ok(())
}

fn ask(q: &str) -> Result<Option<String>> {
    print!("{q}: ");
    io::stdout().flush()?;
    let mut s = String::new();
    if io::stdin().read_line(&mut s)? == 0 {
        bail!("{}", t!("input closed", "ввод прерван"));
    }
    Ok(Some(s.trim().to_string()).filter(|s| !s.is_empty()))
}

fn stream_nmea(mut t: Track, mut out: impl Write) -> io::Result<()> {
    while !STOP.load(Ordering::Relaxed) {
        out.write_all(nmea::sentences(&t.next(1.0), OffsetDateTime::now_utc()).as_bytes())?;
        out.flush()?;
        thread::sleep(Duration::from_secs(1));
    }
    Ok(())
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Scenarios {
    scenario: Vec<Place>,
}

fn file_name(s: &str) -> String {
    s.chars().map(|c| if c.is_alphanumeric() { c } else { '_' }).collect()
}

fn run() -> Result<bool> {
    lang::detect();
    ctrlc::set_handler(|| STOP.store(true, Ordering::Relaxed))?;
    match Cli::parse().cmd {
        None => ui::run(geo::DEFAULT_GEOCODER, true)?,
        Some(Cmd::RouteHelper { engine, dir }) => route::helper(&engine, &dir, ui::already_running)?,
        Some(Cmd::Ui { no_open, geocoder }) => ui::run(&geocoder, !no_open)?,
        Some(Cmd::Browser { run, web, url, prompt }) => open_browser(&run.place, &run.common, &web, &url, prompt)?,
        Some(Cmd::Check { run, web, ip }) => {
            let (_, p, mut t) = prepare(&run.place, &run.common)?;
            describe(&p);
            return run_check(&p, &mut t, &web, ip, None);
        }
        Some(Cmd::Batch { file, common, web, ip, url, out }) => {
            let text = fs::read_to_string(&file).with_context(|| t!("cannot read {}", "не читается {}", file.display()))?;
            let list: Scenarios = toml::from_str(&text).context(s!("error in the scenario file", "ошибка в файле сценариев"))?;
            if url.is_some() {
                fs::create_dir_all(&out)?;
            }
            let (total, mut passed) = (list.scenario.len(), 0);
            for (i, place) in list.scenario.iter().enumerate() {
                if STOP.load(Ordering::Relaxed) {
                    break;
                }
                let name = place.name.clone().unwrap_or_else(|| t!("scenario {}", "сценарий {}", i + 1));
                println!("\n=== {name} ===");
                let shot = out.join(format!("{:02}_{}.png", i + 1, file_name(&name)));
                let res = prepare(place, &common).and_then(|(_, p, mut t)| {
                    describe(&p);
                    run_check(&p, &mut t, &web, ip, url.as_deref().map(|u| (u, shot.as_path())))
                });
                match res {
                    Ok(true) => passed += 1,
                    Ok(false) => {}
                    Err(e) => println!("  FAIL  {e:#}"),
                }
            }
            println!("{}", t!("\nPassed: {passed} of {total}", "\nПройдено: {passed} из {total}"));
            return Ok(passed == total);
        }
        Some(Cmd::Nmea { run, port, baud, tcp }) => {
            let (_, p, t) = prepare(&run.place, &run.common)?;
            describe(&p);
            if let Some(name) = port {
                let s = serialport::new(&name, baud)
                    .timeout(Duration::from_secs(5))
                    .open()
                    .with_context(|| t!("could not open port {name}", "не открылся порт {name}"))?;
                println!("{}", t!("Sending NMEA to {name}, {baud} baud. Ctrl+C to stop.", "NMEA идёт в {name}, {baud} бод. Ctrl+C — стоп."));
                stream_nmea(t, s)?;
            } else if let Some(addr) = tcp {
                let l = TcpListener::bind(&addr).with_context(|| t!("cannot listen on {addr}", "не занять адрес {addr}"))?;
                l.set_nonblocking(true)?;
                println!("{}", t!("Serving NMEA on {addr}. Ctrl+C to stop.", "NMEA отдаётся на {addr}. Ctrl+C — стоп."));
                let (mut t, mut clients) = (t, vec![]);
                while !STOP.load(Ordering::Relaxed) {
                    while let Ok((s, _)) = l.accept() {
                        s.set_nonblocking(false)?;
                        s.set_write_timeout(Some(Duration::from_millis(500)))?;
                        clients.push(s);
                    }
                    let text = nmea::sentences(&t.next(1.0), OffsetDateTime::now_utc());
                    clients.retain_mut(|s| s.write_all(text.as_bytes()).is_ok());
                    thread::sleep(Duration::from_secs(1));
                }
            }
        }
        Some(Cmd::Gpx { run, out, seconds }) => {
            let (_, p, mut t) = prepare(&run.place, &run.common)?;
            describe(&p);
            let start = OffsetDateTime::now_utc().replace_nanosecond(0)?;
            let pts: Vec<_> = (0..seconds).map(|i| (t.next(1.0), start + Duration::from_secs(i as u64))).collect();
            fs::write(&out, nmea::gpx(&pts))?;
            println!("{}", t!("Wrote {} points to {}", "Записано {} точек в {}", pts.len(), out.display()));
        }
        Some(Cmd::Resolve { run }) => {
            let (_, p, _) = prepare(&run.place, &run.common)?;
            println!("{}", serde_json::to_string_pretty(&p)?);
        }
        #[cfg(any(windows, target_os = "linux"))]
        Some(Cmd::System { run, set_timezone, timezone_only, panel }) => {
            let (zone, mut next): (String, Box<dyn FnMut() -> Result<track::Fix>>) = if panel {
                (ui::panel_place()?.0, Box::new(|| ui::panel_place().map(|p| p.1)))
            } else {
                let (_, p, mut t) = prepare(&run.place, &run.common)?;
                describe(&p);
                (p.timezone, Box::new(move || Ok(t.next(1.0))))
            };
            let loc = if timezone_only { None } else { Some(system::Override::new()?) };
            if let Some(l) = &loc {
                l.set(&next()?)?;
                println!("{}", t!("System location is overridden.", "Системная геолокация подменена."));
            }
            let backup = data_dir().join("timezone.bak");
            if set_timezone {
                println!("{}", t!("System time zone: {}", "Системный часовой пояс: {}", system::set_timezone(&zone, &backup)?));
            }
            println!("{}", t!("Ctrl+C restores everything.", "Ctrl+C — вернуть всё как было."));
            let mut result = Ok(());
            while !STOP.load(Ordering::Relaxed) && result.is_ok() {
                thread::sleep(Duration::from_secs(1));
                if let Some(l) = &loc {
                    result = next().and_then(|f| l.set(&f));
                }
            }
            if set_timezone {
                system::restore_timezone(&backup)?;
            }
            result?;
        }
        #[cfg(any(windows, target_os = "linux"))]
        Some(Cmd::Restore) => match system::restore_timezone(&data_dir().join("timezone.bak"))? {
            Some(tz) => println!("{}", t!("Time zone restored: {tz}", "Часовой пояс возвращён: {tz}")),
            None => println!("{}", t!("Nothing to restore.", "Возвращать нечего.")),
        },
        #[cfg(not(any(windows, target_os = "linux")))]
        Some(Cmd::System { .. } | Cmd::Restore) => bail!("{}", t!("this command works only on Windows and Linux", "эта команда работает только в Windows и Linux")),
    }
    Ok(true)
}

fn main() {
    let double_click = std::env::args().len() == 1;
    let code = match run() {
        Ok(true) => 0,
        Ok(false) => 1,
        Err(e) => {
            eprintln!("{}", t!("Error: {e:#}", "Ошибка: {e:#}"));
            2
        }
    };
    if double_click && code != 0 {
        // Started by double click: keep the window open so the error can be read. / Запуск двойным щелчком: не даём окну закрыться вместе с текстом ошибки.
        let _ = ask(s!("\nPress Enter to close", "\nНажмите Enter, чтобы закрыть"));
    }
    std::process::exit(code);
}
