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

const PREFS: [&str; 2] = ["geo.provider.network.url", "geo.provider.ms-windows-location"];

fn lines(port: u16) -> String {
    format!(
        "user_pref(\"{}\", \"http://127.0.0.1:{port}/firefox/geo\");\nuser_pref(\"{}\", false);\n",
        PREFS[0], PREFS[1]
    )
}

/// Real profiles contain prefs.js. / В настоящих профилях есть prefs.js.
fn profiles() -> Vec<PathBuf> {
    let Some(root) = std::env::var_os("APPDATA").map(PathBuf::from) else { return vec![] };
    [r"Mozilla/Firefox", "librewolf", "Waterfox", "Floorp", "zen"]
        .iter()
        .filter_map(|b| fs::read_dir(root.join(b).join("Profiles")).ok())
        .flat_map(|d| d.flatten().map(|e| e.path()))
        .filter(|p| p.join("prefs.js").exists())
        .collect()
}

fn ours(line: &str) -> bool {
    PREFS.iter().any(|p| line.trim_start().starts_with(&format!("user_pref(\"{p}\"")))
}

fn without(text: &str) -> String {
    text.lines().filter(|l| !ours(l)).map(|l| format!("{l}\n")).collect()
}

/// A running Firefox holds this file and rewrites prefs.js on exit.
/// Запущенный Firefox держит этот файл и при выходе переписывает prefs.js.
fn running(profile: &Path) -> bool {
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
