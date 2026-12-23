//! System level on Linux: GeoClue reads a fixed location from /etc/geolocation (GeoClue 2.7+).
//! Системный уровень Linux: GeoClue берёт постоянное место из /etc/geolocation (GeoClue 2.7+).

use crate::track::Fix;
use anyhow::{bail, Context, Result};
use std::{
    cell::Cell,
    fs,
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, Instant},
};

const HEAD: &str = "# geoshift";

pub struct Override {
    file: PathBuf,
    saved: Option<String>,
    written: Cell<Option<Instant>>,
}

impl Override {
    pub fn new() -> Result<Self> {
        Self::at("/etc/geolocation".into())
    }

    fn at(file: PathBuf) -> Result<Self> {
        // A file left by an earlier crash is ours, not the user's. / Файл после сбоя — наш, а не пользователя.
        let saved = fs::read_to_string(&file).ok().filter(|t| !t.starts_with(HEAD));
        Ok(Override { file, saved, written: Cell::new(None) })
    }

    pub fn set(&self, f: &Fix) -> Result<()> {
        // GeoClue waits until the file stops changing, so frequent writes would never be read.
        // GeoClue ждёт, пока файл перестанет меняться: частые записи он бы так и не прочитал.
        if self.written.get().is_some_and(|t| t.elapsed() < Duration::from_secs(15)) {
            return Ok(());
        }
        self.written.set(Some(Instant::now()));
        // Latitude, longitude, altitude, accuracy. / Широта, долгота, высота, точность.
        let text = format!("{HEAD}\n{:.7}\n{:.7}\n0\n{:.1}\n", f.point.lat, f.point.lon, f.accuracy.max(1.0));
        fs::write(&self.file, text).with_context(|| {
            t!("cannot write {}: run the command with sudo", "не записать {}: запустите команду через sudo", self.file.display())
        })
    }
}

impl Drop for Override {
    fn drop(&mut self) {
        let _ = match &self.saved {
            Some(old) => fs::write(&self.file, old),
            None => fs::remove_file(&self.file),
        };
    }
}

fn timedatectl(args: &[&str]) -> Result<String> {
    let out = Command::new("timedatectl").args(args).output().context("timedatectl")?;
    if !out.status.success() {
        bail!("timedatectl: {}", String::from_utf8_lossy(&out.stderr).trim());
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

pub fn set_timezone(iana: &str, backup: &Path) -> Result<String> {
    if !backup.exists() {
        if let Some(d) = backup.parent() {
            fs::create_dir_all(d)?;
        }
        fs::write(backup, timedatectl(&["show", "--property=Timezone", "--value"])?)?;
    }
    timedatectl(&["set-timezone", iana])?;
    Ok(iana.into())
}

pub fn restore_timezone(backup: &Path) -> Result<Option<String>> {
    let Ok(old) = fs::read_to_string(backup) else { return Ok(None) };
    timedatectl(&["set-timezone", &old])?;
    fs::remove_file(backup)?;
    Ok(Some(old))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geo::Point;

    #[test]
    fn file_is_written_and_restored() {
        let file = std::env::temp_dir().join(format!("geoshift-etc-{}", std::process::id()));
        let fix = Fix { point: Point { lat: 52.5, lon: -13.4 }, accuracy: 15.0, speed_ms: 0.0, heading: None };
        {
            let o = Override::at(file.clone()).unwrap();
            o.set(&fix).unwrap();
            assert_eq!(fs::read_to_string(&file).unwrap(), "# geoshift\n52.5000000\n-13.4000000\n0\n15.0\n");
        }
        assert!(!file.exists());
        fs::write(&file, "1\n2\n3\n4\n").unwrap();
        drop(Override::at(file.clone()).map(|o| o.set(&fix)));
        assert_eq!(fs::read_to_string(&file).unwrap(), "1\n2\n3\n4\n");
        fs::remove_file(file).unwrap();
    }
}
