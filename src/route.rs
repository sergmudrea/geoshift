//! A separate IP address for each program, the way VPN clients split traffic: a virtual network adapter
//! receives the traffic, and rules send each program through its own proxy or WireGuard tunnel.
//! The adapter and the rules belong to sing-box, a separate free program that the user installs.
//! Свой IP-адрес каждой программе, как делят трафик VPN-клиенты: его принимает виртуальный сетевой адаптер,
//! а правила отправляют каждую программу через свой прокси или туннель WireGuard.
//! Адаптер и правила обслуживает sing-box, отдельная бесплатная программа, которую ставит пользователь.

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::Duration,
};

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Route {
    #[serde(default)]
    pub id: String,
    /// File name such as telegram.exe, or a full path. / Имя файла, например telegram.exe, или полный путь.
    pub program: String,
    /// Proxy address or the text of a WireGuard file. / Адрес прокси или текст файла WireGuard.
    pub via: String,
}

/// Outbound settings and the text shown without secrets. / Настройки выхода и текст для показа без секретов.
struct Exit {
    settings: Value,
    label: String,
    udp: bool,
    wireguard: bool,
}

fn decode(s: &str) -> Result<String> {
    let (mut out, mut bytes) = (vec![], s.bytes());
    while let Some(b) = bytes.next() {
        if b != b'%' {
            out.push(b);
            continue;
        }
        let hex = [bytes.next().context("%")?, bytes.next().context("%")?];
        out.push(u8::from_str_radix(std::str::from_utf8(&hex)?, 16)?);
    }
    Ok(String::from_utf8(out)?)
}

fn host_port(s: &str) -> Result<(String, u16)> {
    let bad = || s!("write the address as host:port", "адрес пишется как host:port");
    let (host, port) = s.trim_end_matches('/').rsplit_once(':').with_context(bad)?;
    let host = host.trim_start_matches('[').trim_end_matches(']');
    if host.is_empty() || host.contains(|c: char| c.is_whitespace() || "/@\"".contains(c)) {
        bail!("{}", bad());
    }
    Ok((host.into(), port.parse().with_context(bad)?))
}

fn proxy(text: &str) -> Result<Exit> {
    let (scheme, rest) = text.split_once("://").context(s!(
        "paste a proxy address (socks5://host:port) or a WireGuard file",
        "вставьте адрес прокси (socks5://host:port) или файл WireGuard"
    ))?;
    let (login, address) = rest.rsplit_once('@').map_or((None, rest), |(l, a)| (Some(l), a));
    let (host, port) = host_port(address)?;
    let mut v = match scheme {
        "socks5" | "socks5h" => json!({"type": "socks", "version": "5"}),
        "http" => json!({"type": "http"}),
        "https" => json!({"type": "http", "tls": {"enabled": true, "server_name": host}}),
        _ => bail!("{}", t!("unknown proxy type {scheme}", "неизвестный вид прокси {scheme}")),
    };
    v["server"] = json!(host);
    v["server_port"] = json!(port);
    if let Some(l) = login {
        let (user, password) = l.split_once(':').unwrap_or((l, ""));
        v["username"] = json!(decode(user)?);
        v["password"] = json!(decode(password)?);
    }
    Ok(Exit { settings: v, label: format!("{scheme}://{host}:{port}"), udp: scheme.starts_with("socks"), wireguard: false })
}

fn wireguard(text: &str) -> Result<Exit> {
    let (mut section, mut own, mut peers): (_, _, Vec<Value>) = ("", json!({"type": "wireguard"}), vec![]);
    let list = |v: &str| v.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect::<Vec<_>>();
    let mut label = String::new();
    for line in text.lines().map(|l| l.split('#').next().unwrap_or("").trim()).filter(|l| !l.is_empty()) {
        if line.starts_with('[') {
            section = if line.eq_ignore_ascii_case("[Peer]") {
                peers.push(json!({}));
                "peer"
            } else {
                "own"
            };
            continue;
        }
        let Some((key, value)) = line.split_once('=').map(|(k, v)| (k.trim().to_lowercase(), v.trim())) else { continue };
        let peer = peers.last_mut();
        match (section, key.as_str(), peer) {
            ("own", "privatekey", _) => own["private_key"] = json!(value),
            ("own", "address", _) => own["address"] = json!(list(value)),
            ("own", "mtu", _) => own["mtu"] = json!(value.parse::<u32>()?),
            ("peer", "publickey", Some(p)) => p["public_key"] = json!(value),
            ("peer", "presharedkey", Some(p)) => p["pre_shared_key"] = json!(value),
            ("peer", "allowedips", Some(p)) => p["allowed_ips"] = json!(list(value)),
            ("peer", "persistentkeepalive", Some(p)) => p["persistent_keepalive_interval"] = json!(value.parse::<u32>().unwrap_or(0)),
            ("peer", "endpoint", Some(p)) => {
                let (host, port) = host_port(value)?;
                label = format!("WireGuard {host}:{port}");
                p["address"] = json!(host);
                p["port"] = json!(port);
            }
            _ => {}
        }
    }
    let whole = own["private_key"].is_string()
        && own["address"].is_array()
        && !peers.is_empty()
        && peers.iter().all(|p| p["public_key"].is_string() && p["address"].is_string() && p["allowed_ips"].is_array());
    if !whole {
        bail!("{}", s!("the WireGuard file is incomplete", "файл WireGuard неполный"));
    }
    own["peers"] = json!(peers);
    Ok(Exit { settings: own, label, udp: true, wireguard: true })
}

fn exit(via: &str) -> Result<Exit> {
    if via.contains("[Interface]") { wireguard(via) } else { proxy(via.trim()) }
}

impl Route {
    pub fn check(&mut self) -> Result<()> {
        self.program = self.program.trim().trim_matches('"').into();
        self.via = self.via.trim().into();
        if self.program.is_empty() || self.program.contains(char::is_control) {
            bail!("{}", s!("name the program, for example telegram.exe", "укажите программу, например telegram.exe"));
        }
        exit(&self.via).map(drop)
    }

    /// For the panel: no passwords or keys. / Для панели: без паролей и ключей.
    pub fn public(&self) -> Value {
        json!({"id": self.id, "program": self.program, "via": exit(&self.via).map(|e| e.label).unwrap_or_default()})
    }
}

/// Settings for sing-box 1.13 or later. / Настройки для sing-box 1.13 и новее.
pub fn config(routes: &[Route]) -> Result<Value> {
    let (mut outbounds, mut endpoints, mut dns, mut dns_rules) = (vec![json!({"type": "direct", "tag": "direct"})], vec![], vec![json!({"type": "local", "tag": "system"})], vec![]);
    let mut rules = vec![json!({"action": "sniff"}), json!({"protocol": "dns", "action": "hijack-dns"})];
    for r in routes {
        let mut e = exit(&r.via)?;
        let key = if r.program.contains(['/', '\\']) { "process_path" } else { "process_name" };
        e.settings["tag"] = json!(r.id);
        if e.wireguard { &mut endpoints } else { &mut outbounds }.push(e.settings);
        if !e.udp {
            // An HTTP proxy carries no UDP. Refuse it instead of letting it out with the real address.
            // HTTP-прокси не передаёт UDP. Отклоняем, а не выпускаем с настоящим адресом.
            rules.push(json!({key: [r.program], "network": "udp", "action": "reject"}));
        }
        rules.push(json!({key: [r.program], "action": "route", "outbound": r.id}));
        let server = format!("dns-{}", r.id);
        dns.push(json!({"type": "tcp", "tag": server, "server": "1.1.1.1", "detour": r.id}));
        dns_rules.push(json!({key: [r.program], "server": server}));
    }
    Ok(json!({
        "log": {"level": "warn"},
        "dns": {"servers": dns, "rules": dns_rules, "final": "system"},
        "inbounds": [{
            "type": "tun", "tag": "tun", "address": ["172.19.0.1/30", "fdfe:dcba:9876::1/126"],
            "auto_route": true, "strict_route": true,
        }],
        "outbounds": outbounds,
        "endpoints": endpoints,
        "route": {"auto_detect_interface": true, "default_domain_resolver": "system", "rules": rules, "final": "direct"},
    }))
}

pub fn engine() -> Option<PathBuf> {
    let name = if cfg!(windows) { "sing-box.exe" } else { "sing-box" };
    let near = std::env::current_exe().ok().and_then(|e| Some(e.parent()?.to_path_buf()));
    let common = ["/usr/bin", "/usr/local/bin", "/opt/homebrew/bin"].map(PathBuf::from);
    let path = std::env::var_os("PATH").unwrap_or_default();
    near.into_iter().chain(common).chain(std::env::split_paths(&path)).map(|d| d.join(name)).find(|p| p.is_file())
}

/// sing-box 1.12 breaks name lookup for the whole computer on Linux, found by tests/routing.
/// sing-box 1.12 в Linux ломает поиск имён на всём компьютере, это нашёл tests/routing.
fn old(version: &str) -> bool {
    let v = version.split_whitespace().find(|w| w.starts_with(|c: char| c.is_ascii_digit())).unwrap_or("");
    let mut n = v.split('.').map(|x| x.parse::<u32>().unwrap_or(0));
    (n.next().unwrap_or(0), n.next().unwrap_or(0)) < (1, 13)
}

/// Files with keys and passwords are readable only by their owner. / Файлы с ключами читает только владелец.
pub fn write_private(path: &Path, text: &str) -> Result<()> {
    use std::io::Write;
    let mut o = fs::OpenOptions::new();
    o.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    let mut f = o.open(path)?;
    #[cfg(unix)]
    f.set_permissions(std::os::unix::fs::PermissionsExt::from_mode(0o600))?;
    Ok(f.write_all(text.as_bytes())?)
}

const CONFIG: &str = "config.json";
const STATUS: &str = "status";

pub fn status(dir: &Path) -> String {
    let fresh = |p: &Path| fs::metadata(p).and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|e| e.as_secs() < 10));
    let text = fs::read_to_string(dir.join(STATUS)).unwrap_or_default();
    // A running helper refreshes the file. / Работающий помощник обновляет файл.
    if text == "running" && !fresh(&dir.join(STATUS)) { String::new() } else { text }
}

pub fn start(routes: &[Route], dir: &Path) -> Result<()> {
    if cfg!(target_os = "freebsd") {
        bail!("{}", s!("sing-box cannot tell programs apart on FreeBSD", "в FreeBSD sing-box не различает программы"));
    }
    if routes.is_empty() {
        bail!("{}", s!("add a program first", "сначала добавьте программу"));
    }
    let engine = engine().context(s!("sing-box is not installed", "sing-box не установлен"))?;
    let mut ask = Command::new(&engine);
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut ask, 0x0800_0000); // no console window / без окна консоли
    if old(&String::from_utf8_lossy(&ask.arg("version").output()?.stdout)) {
        bail!("{}", s!("sing-box 1.13 or later is needed", "нужен sing-box 1.13 или новее"));
    }
    fs::create_dir_all(dir)?;
    let _ = fs::remove_file(dir.join(STATUS));
    write_private(&dir.join(CONFIG), &serde_json::to_string_pretty(&config(routes)?)?)?;
    let exe = std::env::current_exe()?;
    crate::elevate::run(&exe.to_string_lossy(), &["route-helper", &engine.to_string_lossy(), &dir.to_string_lossy()], None)
}

/// The helper has administrator rights, so it stops when its file disappears.
/// У помощника права администратора, поэтому он останавливается, когда исчезает его файл.
pub fn stop(dir: &Path) {
    let _ = fs::remove_file(dir.join(CONFIG));
}

/// Lets sing-box remove its network rules before it exits. / Даёт sing-box убрать свои сетевые правила перед выходом.
fn end(child: &mut std::process::Child) {
    if cfg!(unix) && child.try_wait().is_ok_and(|s| s.is_none()) {
        let _ = Command::new("kill").arg(child.id().to_string()).status();
        for _ in 0..50 {
            if child.try_wait().is_ok_and(|s| s.is_some()) {
                return;
            }
            thread::sleep(Duration::from_millis(100));
        }
    }
    let _ = child.kill();
    let _ = child.wait();
}

/// Runs with administrator rights: only starts and stops sing-box. / Работает с правами администратора: только запускает и останавливает sing-box.
pub fn helper(engine: &Path, dir: &Path, alive: impl Fn() -> bool) -> Result<()> {
    let (config, status, log) = (dir.join(CONFIG), dir.join(STATUS), dir.join("log"));
    let mut child = Command::new(engine)
        .arg("run").arg("-c").arg(&config).arg("-D").arg(dir)
        .stdin(Stdio::null()).stdout(Stdio::null()).stderr(fs::File::create(&log)?)
        .spawn()
        .with_context(|| engine.display().to_string())?;
    let (mut missed, mut result) = (0, String::new());
    while config.exists() && missed < 5 {
        thread::sleep(Duration::from_secs(1));
        if child.try_wait()?.is_some() {
            let text = fs::read_to_string(&log).unwrap_or_default();
            result = format!("sing-box: {}", text.trim().lines().last().unwrap_or("?"));
            break;
        }
        missed = if alive() { 0 } else { missed + 1 };
        fs::write(&status, "running")?;
    }
    end(&mut child);
    let _ = fs::remove_file(&config);
    let _ = fs::remove_file(&log);
    Ok(fs::write(&status, result)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    const WG: &str = "[Interface]\nPrivateKey = PRIV=\nAddress = 10.0.0.2/32, fd00::2/128\nDNS = 1.1.1.1\nMTU = 1380\n\n[Peer] # home\nPublicKey = PUB=\nAllowedIPs = 0.0.0.0/0, ::/0\nEndpoint = vpn.example.com:51820\nPersistentKeepalive = 25\n";

    fn route(program: &str, via: &str) -> Route {
        Route { id: "r1".into(), program: program.into(), via: via.into() }
    }

    #[test]
    fn proxies() {
        let e = exit("socks5://us%40er:p%3Aw@1.2.3.4:1080").unwrap();
        assert_eq!((e.settings["username"].as_str(), e.settings["password"].as_str()), (Some("us@er"), Some("p:w")));
        assert_eq!(e.label, "socks5://1.2.3.4:1080");
        assert_eq!(exit("http://[::1]:80").unwrap().settings["server"], "::1");
        for bad in ["1.2.3.4:80", "ftp://a:1", "socks5://a", "socks5://:1", "http://a:99999", "[Interface]\nPrivateKey=x"] {
            assert!(route("a", bad).check().is_err(), "{bad}");
        }
        assert!(route(" ", "http://a:1").check().is_err());
    }

    #[test]
    fn engine_version() {
        assert!(old("sing-box version 1.12.25\n\nEnvironment: go1.24.1 linux/amd64") && old("") && old("sing-box version unknown"));
        assert!(!old("sing-box version 1.13.0") && !old("sing-box version 1.14.10") && !old("sing-box version 2.0.0"));
    }

    #[test]
    fn wireguard_file() {
        let c = config(&[route(r"C:\Apps\Telegram.exe", WG)]).unwrap();
        let e = &c["endpoints"][0];
        assert_eq!((e["private_key"].as_str(), e["mtu"].as_u64()), (Some("PRIV="), Some(1380)));
        assert_eq!(e["address"][1], "fd00::2/128");
        assert_eq!(e["peers"][0]["port"], 51820);
        assert_eq!(c["route"]["rules"][2]["process_path"][0], r"C:\Apps\Telegram.exe");
        assert_eq!(c["route"]["rules"][2]["outbound"], "r1");
        assert_eq!(c["route"]["final"], "direct");
    }

    #[test]
    fn http_proxy_never_leaks_udp() {
        let c = config(&[route("app.exe", "http://1.2.3.4:80")]).unwrap();
        assert_eq!(c["route"]["rules"][2]["action"], "reject");
        assert_eq!(c["route"]["rules"][2]["network"], "udp");
        assert_eq!(c["dns"]["servers"][1]["detour"], "r1");
    }

    #[test]
    fn panel_gets_no_secrets() {
        let shown = [route("a", WG).public(), route("b", "socks5://user:secret@h:1").public()].map(|v| v.to_string()).join("");
        assert!(!shown.contains("PRIV") && !shown.contains("secret") && shown.contains("vpn.example.com"));
    }

    /// A stand-in for sing-box: checks start, stop and errors. / Заглушка вместо sing-box: запуск, остановка и ошибки.
    #[cfg(unix)]
    #[test]
    fn helper_stops_with_its_file() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("geoshift-route-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let engine = dir.join("engine");
        let script = |body: &str| {
            fs::write(&engine, format!("#!/bin/sh\n{body}\n")).unwrap();
            fs::set_permissions(&engine, PermissionsExt::from_mode(0o755)).unwrap();
        };
        write_private(&dir.join(CONFIG), "{}").unwrap();
        assert_eq!(fs::metadata(dir.join(CONFIG)).unwrap().permissions().mode() & 0o777, 0o600);
        script("trap 'echo > cleaned; exit 0' TERM\ncd \"$5\"\nwhile :; do sleep 0.1; done");
        let (e, d) = (engine.clone(), dir.clone());
        let work = thread::spawn(move || helper(&e, &d, || true));
        thread::sleep(Duration::from_millis(2500));
        assert_eq!(status(&dir), "running");
        stop(&dir);
        work.join().unwrap().unwrap();
        assert_eq!(status(&dir), "");
        assert!(dir.join("cleaned").exists());

        write_private(&dir.join(CONFIG), "{}").unwrap();
        script("echo 'bad config' >&2; exit 1");
        helper(&engine, &dir, || true).unwrap();
        assert_eq!(status(&dir), "sing-box: bad config");
        fs::remove_dir_all(dir).unwrap();
    }
}
