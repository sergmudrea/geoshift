//! Location access for Windows apps: the same records that the Settings > Privacy > Location page changes. Only the current user's section is written.
//! Доступ программ Windows к местоположению: те же записи, что меняет страница
//! «Параметры — Конфиденциальность — Расположение». Меняем только раздел текущего пользователя.

use anyhow::{bail, Context, Result};
use serde_json::{json, Value};
use winreg::{enums::*, RegKey};

const STORE: &str = r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\location";
const POLICIES: [(&str, &str); 2] = [
    (r"SOFTWARE\Policies\Microsoft\Windows\LocationAndSensors", "DisableLocation"),
    (r"SOFTWARE\Policies\Microsoft\Windows\AppPrivacy", "LetAppsAccessLocation"),
];
const DESKTOP: &str = "NonPackaged";

fn allowed(k: &RegKey) -> Option<bool> {
    k.get_value::<String, _>("Value").ok().map(|v| v.eq_ignore_ascii_case("allow"))
}

/// Last access, Unix seconds (FILETIME in the registry).
/// Последнее обращение, секунды Unix (в реестре — FILETIME).
fn last_used(k: &RegKey) -> Option<u64> {
    let get = |n| k.get_value::<u64, _>(n).unwrap_or(0);
    let t = get("LastUsedTimeStart").max(get("LastUsedTimeStop"));
    (t / 10_000_000).checked_sub(11_644_473_600)
}

/// Administrator policy: shown, never bypassed.
/// Политика администратора: программа её показывает, но не обходит.
fn managed() -> bool {
    let lm = RegKey::predef(HKEY_LOCAL_MACHINE);
    POLICIES.iter().any(|(path, name)| {
        lm.open_subkey(path).and_then(|k| k.get_value::<u32, _>(name)).is_ok_and(|v| v != 0)
    })
}

pub fn read() -> Value {
    let device = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(STORE).ok().and_then(|k| allowed(&k));
    let mut out = json!({
        "supported": true, "device": device, "managed": managed(),
        "user": null, "desktop": null, "apps": [], "recent": [],
    });
    let Ok(root) = RegKey::predef(HKEY_CURRENT_USER).open_subkey(STORE) else { return out };
    out["user"] = json!(allowed(&root));
    let mut apps = vec![];
    for id in root.enum_keys().flatten().filter(|n| n != DESKTOP) {
        let Ok(k) = root.open_subkey(&id) else { continue };
        // No Value means a service record, Settings hides it too.
        // Без Value это служебная запись, в Параметрах её тоже нет.
        let Some(on) = allowed(&k) else { continue };
        let name = id.split('_').next().unwrap_or(&id).to_string();
        apps.push(json!({"id": id, "name": name, "allow": on, "last": last_used(&k)}));
    }
    apps.sort_by_key(|a| a["name"].as_str().unwrap_or("").to_lowercase());
    out["apps"] = json!(apps);
    if let Ok(desktop) = root.open_subkey(DESKTOP) {
        out["desktop"] = json!(allowed(&desktop));
        let mut recent = vec![];
        for id in desktop.enum_keys().flatten() {
            let Ok(k) = desktop.open_subkey(&id) else { continue };
            let path = id.replace('#', "\\");
            let name = path.rsplit('\\').next().unwrap_or(&path).to_string();
            recent.push(json!({"name": name, "path": path, "last": last_used(&k)}));
        }
        recent.sort_by_key(|a| std::cmp::Reverse(a["last"].as_u64()));
        out["recent"] = json!(recent);
    }
    out
}

/// `target`: "user" is the general switch, "desktop" is classic programs, otherwise an app id.
/// `target`: "user" — общий переключатель, "desktop" — классические программы, иначе id приложения.
pub fn write(target: &str, allow: bool) -> Result<()> {
    if managed() {
        bail!("{}", t!("location access is managed by your administrator and cannot be changed here", "доступ к расположению задан администратором, изменить его здесь нельзя"));
    }
    // A fresh profile has no section yet: Windows creates it on first choice, and so do we.
    // На свежем профиле раздела ещё нет: Windows создаёт его при первом выборе, мы тоже.
    let (root, _) = RegKey::predef(HKEY_CURRENT_USER)
        .create_subkey_with_flags(STORE, KEY_READ | KEY_WRITE)
        .context(s!("Windows refused to change the rule", "Windows не дала изменить правило"))?;
    let value = if allow { "Allow" } else { "Deny" };
    if target == "user" {
        return root.set_value("Value", &value).context(s!("Windows refused to change the rule", "Windows не дала изменить правило"));
    }
    if target == "desktop" {
        let k = root.create_subkey_with_flags(DESKTOP, KEY_WRITE);
        return k.and_then(|(k, _)| k.set_value("Value", &value)).context(s!("Windows refused to change the rule", "Windows не дала изменить правило"));
    }
    let name = target;
    // Only existing records are changed: the name comes from the panel.
    // Меняем только существующие записи: имя приходит из панели.
    if !root.enum_keys().flatten().any(|k| k == name) {
        bail!("{}", t!("app not found", "программа не найдена"));
    }
    root.open_subkey_with_flags(name, KEY_READ | KEY_WRITE)
        .and_then(|k| k.set_value("Value", &value))
        .context(s!("Windows refused to change the rule", "Windows не дала изменить правило"))
}

/// The computer-wide switch is in the administrator section: Windows asks for confirmation (UAC).
/// Главный выключатель компьютера лежит в разделе администратора: Windows спросит подтверждение (UAC).
pub fn write_device(allow: bool) -> Result<()> {
    if managed() {
        bail!("{}", t!("location access is managed by your administrator and cannot be changed here", "доступ к расположению задан администратором, изменить его здесь нельзя"));
    }
    let value = if allow { "Allow" } else { "Deny" };
    let key = format!("HKLM\\{STORE}");
    crate::elevate::run("reg.exe", &["add", &key, "/v", "Value", "/t", "REG_SZ", "/d", value, "/f"], Some(30))
}

/// Virtual GPS driver: the script asks for administrator rights itself through `elevate`.
/// Драйвер виртуального GPS: права администратора запрашивает `elevate`.
fn gps_script() -> Result<std::path::PathBuf> {
    let near = std::env::current_exe()?.parent().context("exe")?.join("driver").join("geoshift-gps.ps1");
    if !near.exists() {
        bail!("{}", t!("driver files not found: {}", "файлы драйвера не найдены: {}", near.display()));
    }
    Ok(near)
}

pub fn gps_state() -> Value {
    // The device appears under this key once installed. / После установки устройство появляется в этом разделе.
    let device = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(r"SYSTEM\CurrentControlSet\Services\WUDFRd\Enum").ok();
    let on = device.is_some_and(|k| k.enum_values().flatten().any(|(_, v)| v.to_string().to_uppercase().contains(r"ROOT\GEOSHIFTGPS")))
        || RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(r"SYSTEM\CurrentControlSet\Enum\ROOT\GEOSHIFTGPS").is_ok_and(|k| k.enum_keys().next().is_some());
    json!({"available": gps_script().is_ok(), "installed": on})
}

pub fn gps_set(install: bool) -> Result<()> {
    let script = gps_script()?;
    let action = if install { "install" } else { "remove" };
    let args = ["-NoProfile", "-ExecutionPolicy", "Bypass", "-File", &script.to_string_lossy(), action];
    crate::elevate::run("powershell.exe", &args, Some(120))?;
    if gps_state()["installed"] != install {
        bail!("{}", s!("Windows did not finish the driver change", "Windows не завершила изменение драйвера"));
    }
    Ok(())
}

/// The driver reads this file every second. / Драйвер читает этот файл каждую секунду.
pub fn gps_write(at: Option<crate::track::Fix>) {
    let Some(dir) = std::env::var_os("ProgramData").map(|d| std::path::PathBuf::from(d).join("Geoshift")) else { return };
    let file = dir.join("position.txt");
    match at {
        Some(f) => {
            let _ = std::fs::create_dir_all(&dir);
            let _ = std::fs::write(file, format!("{:.7} {:.7} {:.0}", f.point.lat, f.point.lon, f.accuracy.max(1.0)));
        }
        None => drop(std::fs::remove_file(file)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Changes and restores a real setting: cargo test -- --ignored
    /// Меняет и возвращает настоящую настройку: cargo test -- --ignored
    #[test]
    #[ignore]
    fn desktop_switch_round_trip() {
        let before = read();
        println!("{before:#}");
        for target in ["user", "desktop"] {
            let was = before[target].as_bool().unwrap_or(true);
            write(target, !was).unwrap();
            assert_eq!(read()[target], !was);
            write(target, was).unwrap();
            assert_eq!(read()[target], was);
        }
        assert!(write(r"..\webcam", true).is_err());
    }
}
