//! A location service for one program on Linux: a private D-Bus with the standard GeoClue interface.
//! The program is started with the address of this bus, so other programs keep the real service.
//! Служба геолокации для одной программы в Linux: отдельная шина D-Bus со стандартным интерфейсом GeoClue.
//! Программа запускается с адресом этой шины, поэтому у остальных остаётся настоящая служба.

use crate::{geo::distance, track::Fix};
use anyhow::{Context, Result};
use std::{
    collections::HashMap,
    fs,
    io::{BufRead, BufReader},
    path::Path,
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex},
    time::{Instant, SystemTime, UNIX_EPOCH},
};
use zbus::{
    blocking::Connection,
    fdo,
    message::Header,
    object_server::{ObjectServer, SignalEmitter},
    zvariant::{ObjectPath, OwnedObjectPath},
};

const ROOT: &str = "/org/freedesktop/GeoClue2";
const CONFIG: &str = r#"<!DOCTYPE busconfig PUBLIC "-//freedesktop//DTD D-Bus Bus Configuration 1.0//EN" "http://www.freedesktop.org/standards/dbus/1.0/busconfig.dtd">
<busconfig>
  <listen>unix:tmpdir=/tmp</listen>
  <auth>EXTERNAL</auth>
  <policy context="default"><allow send_destination="*" eavesdrop="true"/><allow eavesdrop="true"/><allow own="*"/></policy>
</busconfig>
"#;

type Shared = Arc<Mutex<State>>;

#[derive(Default)]
struct State {
    fix: Option<Fix>,
    next: u64,
    clients: HashMap<OwnedObjectPath, String>,
}

struct Manager(Shared);

impl Manager {
    async fn add(&self, server: &ObjectServer, sender: String) -> fdo::Result<OwnedObjectPath> {
        let path = {
            let mut s = self.0.lock().unwrap();
            s.next += 1;
            let path = object(&format!("{ROOT}/Client/{}", s.next))?;
            s.clients.insert(path.clone(), sender);
            path
        };
        server.at(&path, Client::new(path.clone())).await?;
        Ok(path)
    }
}

fn object(path: &str) -> fdo::Result<OwnedObjectPath> {
    OwnedObjectPath::try_from(path).map_err(|e| fdo::Error::Failed(e.to_string()))
}

#[zbus::interface(name = "org.freedesktop.GeoClue2.Manager")]
impl Manager {
    /// The same program gets the same client. / Та же программа получает того же клиента.
    async fn get_client(&self, #[zbus(header)] h: Header<'_>, #[zbus(object_server)] server: &ObjectServer) -> fdo::Result<OwnedObjectPath> {
        let sender = h.sender().map(|s| s.to_string()).unwrap_or_default();
        let old = self.0.lock().unwrap().clients.iter().find(|(_, s)| **s == sender).map(|(p, _)| p.clone());
        match old {
            Some(p) => Ok(p),
            None => self.add(server, sender).await,
        }
    }

    async fn create_client(&self, #[zbus(object_server)] server: &ObjectServer) -> fdo::Result<OwnedObjectPath> {
        self.add(server, String::new()).await
    }

    async fn delete_client(&self, client: OwnedObjectPath, #[zbus(object_server)] server: &ObjectServer) -> fdo::Result<()> {
        if self.0.lock().unwrap().clients.remove(&client).is_some() {
            server.remove::<Client, _>(&client).await?;
        }
        Ok(())
    }

    fn add_agent(&self, _id: &str) {}

    #[zbus(property)]
    fn in_use(&self) -> bool {
        !self.0.lock().unwrap().clients.is_empty()
    }

    /// 8 means exact. / 8 — точное место.
    #[zbus(property)]
    fn available_accuracy_level(&self) -> u32 {
        8
    }
}

struct Client {
    path: OwnedObjectPath,
    location: OwnedObjectPath,
    active: bool,
    desktop: String,
    distance: u32,
    time: u32,
    level: u32,
    sent: Option<(Fix, Instant)>,
    count: u64,
}

impl Client {
    fn new(path: OwnedObjectPath) -> Self {
        let location = ObjectPath::from_static_str_unchecked("/").into();
        Client { path, location, active: false, desktop: String::new(), distance: 0, time: 0, level: 8, sent: None, count: 0 }
    }

    /// The program itself sets how far and how often. / Как далеко и как часто сообщать, задаёт сама программа.
    fn due(&self, fix: &Fix) -> bool {
        self.active && self.sent.is_none_or(|(old, at)| {
            distance(old.point, fix.point) >= f64::from(self.distance) && at.elapsed().as_secs() >= u64::from(self.time)
        })
    }
}

#[zbus::interface(name = "org.freedesktop.GeoClue2.Client")]
impl Client {
    fn start(&mut self) {
        self.active = true;
        self.sent = None;
    }

    fn stop(&mut self) {
        self.active = false;
    }

    #[zbus(property)]
    fn location(&self) -> OwnedObjectPath {
        self.location.clone()
    }

    #[zbus(property)]
    fn active(&self) -> bool {
        self.active
    }

    #[zbus(property)]
    fn desktop_id(&self) -> String {
        self.desktop.clone()
    }

    #[zbus(property)]
    fn set_desktop_id(&mut self, v: String) {
        self.desktop = v;
    }

    #[zbus(property)]
    fn distance_threshold(&self) -> u32 {
        self.distance
    }

    #[zbus(property)]
    fn set_distance_threshold(&mut self, v: u32) {
        self.distance = v;
    }

    #[zbus(property)]
    fn time_threshold(&self) -> u32 {
        self.time
    }

    #[zbus(property)]
    fn set_time_threshold(&mut self, v: u32) {
        self.time = v;
    }

    #[zbus(property)]
    fn requested_accuracy_level(&self) -> u32 {
        self.level
    }

    #[zbus(property)]
    fn set_requested_accuracy_level(&mut self, v: u32) {
        self.level = v;
    }

    #[zbus(signal)]
    async fn location_updated(emitter: &SignalEmitter<'_>, old: ObjectPath<'_>, new: ObjectPath<'_>) -> zbus::Result<()>;
}

struct Location(Fix, (u64, u64));

#[zbus::interface(name = "org.freedesktop.GeoClue2.Location")]
impl Location {
    #[zbus(property)]
    fn latitude(&self) -> f64 {
        self.0.point.lat
    }

    #[zbus(property)]
    fn longitude(&self) -> f64 {
        self.0.point.lon
    }

    #[zbus(property)]
    fn accuracy(&self) -> f64 {
        self.0.accuracy.max(1.0)
    }

    /// GeoClue's own value for "unknown". / Так GeoClue обозначает «неизвестно».
    #[zbus(property)]
    fn altitude(&self) -> f64 {
        -f64::MAX
    }

    #[zbus(property)]
    fn speed(&self) -> f64 {
        self.0.heading.map_or(-1.0, |_| self.0.speed_ms)
    }

    #[zbus(property)]
    fn heading(&self) -> f64 {
        self.0.heading.unwrap_or(-1.0)
    }

    #[zbus(property)]
    fn description(&self) -> String {
        String::new()
    }

    #[zbus(property)]
    fn timestamp(&self) -> (u64, u64) {
        self.1
    }
}

pub struct Service {
    pub address: String,
    state: Shared,
    connection: Connection,
    bus: Child,
}

impl Service {
    pub fn start(dir: &Path) -> Result<Service> {
        fs::create_dir_all(dir)?;
        let config = dir.join("bus.conf");
        fs::write(&config, CONFIG)?;
        let mut bus = Command::new("dbus-daemon")
            .arg(format!("--config-file={}", config.display()))
            .args(["--nofork", "--print-address=1"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .spawn()
            .context(s!("dbus-daemon not found: install the package dbus-daemon (dbus on Arch)", "dbus-daemon не найден: установите пакет dbus-daemon (в Arch — dbus)"))?;
        let mut address = String::new();
        BufReader::new(bus.stdout.take().context("stdout")?).read_line(&mut address)?;
        let address = address.trim().to_string();
        let state = Shared::default();
        let open = || -> zbus::Result<Connection> {
            zbus::blocking::connection::Builder::address(address.as_str())?
                .serve_at(format!("{ROOT}/Manager"), Manager(state.clone()))?
                .name("org.freedesktop.GeoClue2")?
                .build()
        };
        match open() {
            Ok(connection) => Ok(Service { address, state, connection, bus }),
            Err(e) => {
                let _ = bus.kill();
                let _ = bus.wait();
                Err(e).context("D-Bus")
            }
        }
    }

    /// None: programs hear nothing new, and never the real place. / None: программы не узнают ничего нового, в том числе настоящего места.
    pub fn set(&self, fix: Option<Fix>) -> Result<()> {
        let clients: Vec<_> = {
            let mut s = self.state.lock().unwrap();
            s.fix = fix;
            s.clients.keys().cloned().collect()
        };
        let Some(fix) = fix else { return Ok(()) };
        let server = self.connection.object_server();
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
        for path in clients {
            let Ok(client) = server.interface::<_, Client>(&path) else { continue };
            let (old, new, stale) = {
                let mut c = client.get_mut();
                if !c.due(&fix) {
                    continue;
                }
                c.count += 1;
                let new = object(&format!("{}/Location/{}", c.path.as_str(), c.count))?;
                server.at(&new, Location(fix, (now.as_secs(), now.subsec_micros().into())))?;
                c.sent = Some((fix, Instant::now()));
                let old = std::mem::replace(&mut c.location, new.clone());
                // The previous point stays readable for a while. / Прежнюю точку ещё можно дочитать.
                (old, new, c.count.checked_sub(3).filter(|n| *n > 0).map(|n| format!("{}/Location/{n}", c.path.as_str())))
            };
            zbus::block_on(Client::location_updated(client.signal_emitter(), old.as_ref(), new.as_ref()))?;
            if let Some(p) = stale {
                let _ = server.remove::<Location, _>(p);
            }
        }
        Ok(())
    }

    /// Whether the program has asked for the place. / Спрашивала ли программа место.
    pub fn asked(&self) -> bool {
        !self.state.lock().unwrap().clients.is_empty()
    }
}

impl Drop for Service {
    fn drop(&mut self) {
        let _ = self.bus.kill();
        let _ = self.bus.wait();
        if let Some(path) = self.address.split(',').next().and_then(|a| a.strip_prefix("unix:path=")) {
            let _ = fs::remove_file(path);
        }
    }
}
