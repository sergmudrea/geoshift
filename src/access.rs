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

/// Последнее обращение, секунды Unix (в реестре — FILETIME).
fn last_used(k: &RegKey) -> Option<u64> {
    let get = |n| k.get_value::<u64, _>(n).unwrap_or(0);
    let t = get("LastUsedTimeStart").max(get("LastUsedTimeStop"));
    (t / 10_000_000).checked_sub(11_644_473_600)
}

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

/// `target`: "user" — общий переключатель, "desktop" — классические программы, иначе id приложения.
pub fn write(target: &str, allow: bool) -> Result<()> {
    if managed() {
        bail!("доступ к расположению задан администратором, изменить его здесь нельзя");
    }
    // На свежем профиле раздела ещё нет: Windows создаёт его при первом выборе, мы тоже.
    let (root, _) = RegKey::predef(HKEY_CURRENT_USER)
        .create_subkey_with_flags(STORE, KEY_READ | KEY_WRITE)
        .context("Windows не дала изменить правило")?;
    let value = if allow { "Allow" } else { "Deny" };
    if target == "user" {
        return root.set_value("Value", &value).context("Windows не дала изменить правило");
    }
    if target == "desktop" {
        let k = root.create_subkey_with_flags(DESKTOP, KEY_WRITE);
        return k.and_then(|(k, _)| k.set_value("Value", &value)).context("Windows не дала изменить правило");
    }
    let name = target;
    // Меняем только существующие записи: имя приходит из панели.
    if !root.enum_keys().flatten().any(|k| k == name) {
        bail!("программа не найдена");
    }
    root.open_subkey_with_flags(name, KEY_READ | KEY_WRITE)
        .and_then(|k| k.set_value("Value", &value))
        .context("Windows не дала изменить правило")
}

/// Главный выключатель компьютера лежит в разделе администратора: Windows спросит подтверждение (UAC).
pub fn write_device(allow: bool) -> Result<()> {
    use windows::{
        core::{w, HSTRING},
        Win32::{
            Foundation::CloseHandle,
            System::Threading::{GetExitCodeProcess, WaitForSingleObject},
            UI::{
                Shell::{ShellExecuteExW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW},
                WindowsAndMessaging::SW_HIDE,
            },
        },
    };
    if managed() {
        bail!("доступ к расположению задан администратором, изменить его здесь нельзя");
    }
    let value = if allow { "Allow" } else { "Deny" };
    let args = HSTRING::from(format!("add \"HKLM\\{STORE}\" /v Value /t REG_SZ /d {value} /f"));
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS,
        lpVerb: w!("runas"),
        lpFile: w!("reg.exe"),
        lpParameters: windows::core::PCWSTR(args.as_ptr()),
        nShow: SW_HIDE.0,
        ..Default::default()
    };
    let mut code = 1;
    // SAFETY: строки живут до конца вызова, дескриптор процесса закрываем сами.
    unsafe {
        ShellExecuteExW(&mut info).context("подтверждение не получено")?;
        WaitForSingleObject(info.hProcess, 30_000);
        let _ = GetExitCodeProcess(info.hProcess, &mut code);
        let _ = CloseHandle(info.hProcess);
    }
    if code != 0 {
        bail!("Windows не дала изменить главный выключатель");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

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
