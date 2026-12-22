//! Windows system level: official location override and time zone.
//! Windows system level: official location override and time zone.
//! Системный уровень Windows: официальная подмена геолокации и часовой пояс.

use crate::track::Fix;
use anyhow::{bail, Context, Result};
use std::{fs, path::Path, process::Command};
use windows::{
    core::{s as pcstr, w, PCSTR},
    Devices::Geolocation::{
        BasicGeoposition, PositionSource,
        Provider::{GeolocationProvider, LocationOverrideStatus},
    },
    Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW},
};

pub struct Override(GeolocationProvider);

impl Override {
    pub fn new() -> Result<Self> {
        GeolocationProvider::new()
            .map(Override)
            .context(s!("this Windows build has no GeolocationProvider API (a recent Windows 11 is needed)", s!("this Windows build has no GeolocationProvider API (a recent Windows 11 is needed)", "в этой сборке Windows нет API GeolocationProvider (нужна свежая Windows 11)")))
    }

    pub fn set(&self, f: &Fix) -> Result<()> {
        let pos = BasicGeoposition { Latitude: f.point.lat, Longitude: f.point.lon, Altitude: 0.0 };
        let status = self
            .0
            .SetOverridePosition(pos, PositionSource::Satellite, f.accuracy.max(1.0))
            .context(s!("Windows rejected the override", s!("Windows rejected the override", "Windows отклонила подмену")))?;
        match status {
            LocationOverrideStatus::Success => Ok(()),
            LocationOverrideStatus::AccessDenied => bail!("{}", s!(
                "access denied: Microsoft gives this API out by token (Limited Access Feature). Use \"geoshift browser\" for browsers and \"geoshift nmea\" for programs with GPS support",
                "доступ запрещён: Microsoft выдаёт этот API по токену (Limited Access Feature). Для браузера используйте «geoshift browser», для программ с GPS-приёмником «geoshift nmea»"
            )),
            LocationOverrideStatus::AlreadyStarted => bail!("{}", t!("another program already holds the override (Remote Desktop, for example)", "подмену уже держит другая программа (например, удалённый рабочий стол)")),
            _ => bail!("{}", t!("unknown override error", "неизвестная ошибка подмены")),
        }
    }
}

impl Drop for Override {
    fn drop(&mut self) {
        let _ = self.0.ClearOverridePosition();
    }
}

/// IANA -> Windows zone name through the system icu.dll (Windows 10 1903+).
/// IANA -> Windows zone name through the system icu.dll (Windows 10 1903+).
/// IANA -> имя пояса Windows через системную icu.dll (Windows 10 1903+).
fn windows_zone(iana: &str) -> Result<String> {
    type Func = unsafe extern "C" fn(*const u16, i32, *mut u16, i32, *mut i32) -> i32;
    let id: Vec<u16> = iana.encode_utf16().collect();
    let mut buf = [0u16; 128];
    let mut err = 0i32;
    // SAFETY: ucal_getWindowsTimeZoneID signature is from icu.h, buffers outlive the call.
    // SAFETY: ucal_getWindowsTimeZoneID signature is from icu.h, buffers outlive the call.
    // SAFETY: сигнатура ucal_getWindowsTimeZoneID из icu.h, буферы живут до конца вызова.
    let n = unsafe {
        let lib = LoadLibraryW(w!("icu.dll")).context(s!("icu.dll not found (Windows 10 1903 or later is needed)", "icu.dll не найдена (нужна Windows 10 1903 или новее)"))?;
        let name: PCSTR = pcstr!("ucal_getWindowsTimeZoneID");
        let f = GetProcAddress(lib, name).context(s!("icu.dll lacks the needed function", "в icu.dll нет нужной функции"))?;
        let f: Func = std::mem::transmute(f);
        f(id.as_ptr(), id.len() as i32, buf.as_mut_ptr(), buf.len() as i32, &mut err)
    };
    if err > 0 || n <= 0 {
        bail!("{}", t!("no Windows equivalent for time zone {iana}", "для пояса {iana} нет соответствия в Windows"));
    }
    Ok(String::from_utf16_lossy(&buf[..n as usize]))
}

fn tzutil(args: &[&str]) -> Result<String> {
    let out = Command::new("tzutil").args(args).output().context(s!("could not start tzutil", "не запустился tzutil"))?;
    if !out.status.success() {
        bail!("tzutil: {}", String::from_utf8_lossy(&out.stderr).trim());
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// Changes the Windows time zone and saves the old one to a file, in case the window is simply closed.
/// Changes the Windows time zone and saves the old one to a file, in case the window is simply closed.
/// Меняет пояс Windows, сохранив прежний в файл: он пригодится, если окно закроют крестиком.
pub fn set_timezone(iana: &str, backup: &Path) -> Result<String> {
    let new = windows_zone(iana)?;
    if !backup.exists() {
        if let Some(d) = backup.parent() {
            fs::create_dir_all(d)?;
        }
        fs::write(backup, tzutil(&["/g"])?)?;
    }
    tzutil(&["/s", &new])?;
    Ok(new)
}

pub fn restore_timezone(backup: &Path) -> Result<Option<String>> {
    let Ok(old) = fs::read_to_string(backup) else { return Ok(None) };
    tzutil(&["/s", &old])?;
    fs::remove_file(backup)?;
    Ok(Some(old))
}
