//! Firefox and its relatives. Firefox has a documented setting for its location service address;
//! here it points to this program. No extension is needed, but the place is shared by all sites.
//! Firefox и родственные браузеры. У Firefox есть штатная настройка адреса службы геолокации;
//! здесь она указывает на эту программу. Расширение не нужно, но место одно на все сайты.

use anyhow::{bail, Context, Result};
use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
};

const URL: &str = "geo.provider.network.url";
/// System sources that would answer instead of the program. / Системные источники, которые ответили бы вместо программы.
const SOURCES: &[&str] = if cfg!(windows) {
    &["geo.provider.ms-windows-location"]
} else if cfg!(target_os = "macos") {
    &["geo.provider.use_corelocation"]
} else {
    &["geo.provider.use_geoclue", "geo.provider.use_gpsd"]
};

fn lines(port: u16) -> String {
    let mut t = format!("user_pref(\"{URL}\", \"http://127.0.0.1:{port}/firefox/geo\");\n");
    for s in SOURCES {
        t += &format!("user_pref(\"{s}\", false);\n");
    }
    t
}

/// Folders that hold profiles. / Папки с профилями.
fn roots() -> Vec<PathBuf> {
    let home = crate::home();
    if cfg!(target_os = "macos") {
        let base = home.join("Library/Application Support");
        return ["Firefox", "librewolf", "Waterfox", "Floorp", "zen"].map(|b| base.join(b).join("Profiles")).into();
    }
    if cfg!(windows) {
        let Some(base) = std::env::var_os("APPDATA").map(PathBuf::from) else { return vec![] };
        return ["Mozilla/Firefox", "librewolf", "Waterfox", "Floorp", "zen"].map(|b| base.join(b).join("Profiles")).into();
    }
    [".mozilla/firefox", ".config/mozilla/firefox", "snap/firefox/common/.mozilla/firefox", ".librewolf", ".waterfox", ".floorp", ".zen"]
        .map(|b| home.join(b))
        .into()
}

/// Real profiles contain prefs.js. / В настоящих профилях есть prefs.js.
fn profiles() -> Vec<PathBuf> {
    roots()
        .into_iter()
        .filter_map(|r| fs::read_dir(r).ok())
        .flat_map(|d| d.flatten().map(|e| e.path()))
        .filter(|p| p.join("prefs.js").exists())
        .collect()
}

fn ours(line: &str) -> bool {
    SOURCES.iter().chain([&URL]).any(|p| line.trim_start().starts_with(&format!("user_pref(\"{p}\"")))
}

fn without(text: &str) -> String {
    text.lines().filter(|l| !ours(l)).map(|l| format!("{l}\n")).collect()
}

/// A running Firefox holds this file and rewrites prefs.js on exit.
/// Запущенный Firefox держит этот файл и при выходе переписывает prefs.js.
fn running(profile: &Path) -> bool {
    if cfg!(not(windows)) {
        // Firefox leaves a link to "address:+pid"; macOS only keeps the lock file open.
        // Firefox оставляет ссылку «адрес:+pid»; в macOS только держит файл открытым.
        let ok = |c: &mut std::process::Command| c.output().is_ok_and(|o| o.status.success());
        if cfg!(target_os = "macos") {
            return ok(std::process::Command::new("lsof").arg("-t").arg(profile.join(".parentlock")));
        }
        let link = fs::read_link(profile.join("lock")).unwrap_or_default();
        let pid = link.to_string_lossy().rsplit('+').next().unwrap_or("").to_string();
        return !pid.is_empty() && pid.bytes().all(|b| b.is_ascii_digit()) && ok(std::process::Command::new("kill").args(["-0", &pid]));
    }
    let lock = profile.join("parent.lock");
    lock.exists() && fs::OpenOptions::new().write(true).open(lock).is_err()
}

fn enabled(profile: &Path) -> bool {
    fs::read_to_string(profile.join("user.js")).is_ok_and(|t| t.lines().any(ours))
}

pub fn state() -> Value {
    let all = profiles();
    json!({"profiles": all.len(), "on": all.iter().any(|p| enabled(p)), "running": all.iter().any(|p| running(p))})
}

pub fn set(on: bool, port: u16) -> Result<()> {
    let all = profiles();
    if all.is_empty() {
        bail!("{}", s!("no Firefox profile found", "профиль Firefox не найден"));
    }
    if !on && all.iter().any(|p| running(p)) {
        bail!("{}", s!("close Firefox first, or it will write the settings back", "сначала закройте Firefox, иначе он запишет настройки обратно"));
    }
    all.iter().try_for_each(|p| apply(p, on, port))
}

fn apply(profile: &Path, on: bool, port: u16) -> Result<()> {
    let user = profile.join("user.js");
    let old = fs::read_to_string(&user).unwrap_or_default();
    let mut new = without(&old);
    if on {
        new += &lines(port);
    } else {
        // Firefox copies user.js into prefs.js, so clean both. / Firefox переносит user.js в prefs.js, чистим оба.
        let prefs = profile.join("prefs.js");
        let text = fs::read_to_string(&prefs)?;
        fs::write(&prefs, without(&text)).context(s!("could not write Firefox settings", "не записать настройки Firefox"))?;
    }
    fs::write(&user, new).context(s!("could not write Firefox settings", "не записать настройки Firefox"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn user_settings_survive() {
        let dir = std::env::temp_dir().join(format!("geoshift-moz-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let own = "user_pref(\"browser.startup.page\", 3);\n";
        fs::write(dir.join("user.js"), own).unwrap();
        fs::write(dir.join("prefs.js"), format!("{own}{}", lines(1))).unwrap();
        apply(&dir, true, 47800).unwrap();
        apply(&dir, true, 47800).unwrap();
        assert!(enabled(&dir));
        assert_eq!(fs::read_to_string(dir.join("user.js")).unwrap(), format!("{own}{}", lines(47800)));
        apply(&dir, false, 47800).unwrap();
        assert!(!enabled(&dir));
        assert_eq!(fs::read_to_string(dir.join("user.js")).unwrap(), own);
        assert_eq!(fs::read_to_string(dir.join("prefs.js")).unwrap(), own);
        fs::remove_dir_all(dir).unwrap();
    }
}
