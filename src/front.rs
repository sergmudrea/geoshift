//! "The place follows the active window": each installed program has its own place,
//! and the system location switches when you switch windows. Windows does not tell a GPS driver
//! which program asks, so different places at the same moment need capsules.
//! «Место за активным окном»: у каждой установленной программы своё место,
//! и системное место меняется вместе с окном. Windows не сообщает драйверу GPS, какая программа спрашивает,
//! поэтому для разных мест в один и тот же момент нужны капсулы.

use anyhow::{bail, Result};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Rule {
    #[serde(default)]
    pub id: String,
    /// File name such as maps.exe, or a full path. / Имя файла, например maps.exe, или полный путь.
    pub program: String,
    pub place: String,
}

impl Rule {
    pub fn check(&mut self) -> Result<()> {
        self.program = self.program.trim().trim_matches('"').into();
        if self.program.is_empty() || self.program.contains(char::is_control) {
            bail!("{}", s!("name the program, for example telegram.exe", "укажите программу, например telegram.exe"));
        }
        Ok(())
    }
}

/// The rule for a program; a full path wins over a file name. / Правило для программы; полный путь главнее имени файла.
pub fn find<'a>(rules: &'a [Rule], path: &str) -> Option<&'a Rule> {
    let name = path.rsplit(['\\', '/']).next().unwrap_or(path);
    let by = |what: &str| rules.iter().find(|r| r.program.to_lowercase() == what.to_lowercase());
    by(path).or_else(|| by(name))
}

#[cfg(windows)]
mod windows_only {
    use windows::{
        core::{BOOL, PWSTR},
        Win32::{
            Foundation::{CloseHandle, HWND, LPARAM},
            System::Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION},
            UI::WindowsAndMessaging::{EnumChildWindows, EnumWindows, GetForegroundWindow, GetWindowTextLengthW, GetWindowThreadProcessId, IsWindowVisible},
        },
    };

    fn owner(window: HWND) -> u32 {
        let mut id = 0;
        // SAFETY: the pointer is valid for the call. / SAFETY: указатель действителен на время вызова.
        unsafe { GetWindowThreadProcessId(window, Some(&mut id)) };
        id
    }

    fn path(process: u32) -> Option<String> {
        let mut text = [0u16; 1024];
        let mut length = text.len() as u32;
        // SAFETY: the buffer and its length match, the handle is closed. / SAFETY: буфер и длина согласованы, дескриптор закрывается.
        unsafe {
            let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process).ok()?;
            let ok = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(text.as_mut_ptr()), &mut length);
            let _ = CloseHandle(h);
            ok.ok()?;
        }
        Some(String::from_utf16_lossy(&text[..length as usize]))
    }

    /// Store apps are shown inside a shared frame process; the app itself owns a child window.
    /// Приложения из Store показывает общий процесс-рамка, а само приложение владеет дочерним окном.
    fn program(window: HWND) -> Option<String> {
        extern "system" fn other(child: HWND, data: LPARAM) -> BOOL {
            // SAFETY: `data` points to `ids` below, alive during the enumeration. / SAFETY: `data` указывает на `ids` ниже, они живы во время перебора.
            let ids = unsafe { &mut *(data.0 as *mut (u32, u32)) };
            let id = owner(child);
            if id != 0 && id != ids.0 {
                ids.1 = id;
            }
            BOOL::from(ids.1 == 0)
        }
        let id = owner(window);
        let own = path(id)?;
        if !own.to_lowercase().ends_with("\\applicationframehost.exe") {
            return Some(own);
        }
        let mut ids = (id, 0u32);
        // SAFETY: see `other`. / SAFETY: см. `other`.
        unsafe { let _ = EnumChildWindows(Some(window), Some(other), LPARAM(&mut ids as *mut _ as isize)); }
        path(ids.1).or(Some(own))
    }

    pub fn active() -> Option<String> {
        // SAFETY: no arguments. / SAFETY: без аргументов.
        let w = unsafe { GetForegroundWindow() };
        if w.is_invalid() { None } else { program(w) }
    }

    /// Programs that have a window now. / Программы, у которых сейчас есть окно.
    pub fn open() -> Vec<String> {
        extern "system" fn add(w: HWND, data: LPARAM) -> BOOL {
            // SAFETY: `data` points to `list` below. / SAFETY: `data` указывает на `list` ниже.
            let list = unsafe { &mut *(data.0 as *mut Vec<String>) };
            if unsafe { IsWindowVisible(w).as_bool() && GetWindowTextLengthW(w) > 0 } {
                list.extend(program(w).and_then(|p| Some(p.rsplit('\\').next()?.to_string())));
            }
            BOOL::from(true)
        }
        let mut list: Vec<String> = vec![];
        // SAFETY: see `add`. / SAFETY: см. `add`.
        unsafe { let _ = EnumWindows(Some(add), LPARAM(&mut list as *mut _ as isize)); }
        list.sort_by_key(|n| n.to_lowercase());
        list.dedup();
        list
    }
}

#[cfg(windows)]
pub use windows_only::{active, open};

#[cfg(not(windows))]
pub fn active() -> Option<String> {
    None
}

#[cfg(not(windows))]
pub fn open() -> Vec<String> {
    vec![]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn path_wins_over_name() {
        let rule = |program: &str, place: &str| Rule { id: String::new(), program: program.into(), place: place.into() };
        let rules = [rule("Maps.exe", "p1"), rule(r"C:\Beta\maps.exe", "p2")];
        assert_eq!(find(&rules, r"C:\Apps\MAPS.EXE").unwrap().place, "p1");
        assert_eq!(find(&rules, r"c:\beta\Maps.exe").unwrap().place, "p2");
        assert!(find(&rules, r"C:\Apps\notmaps.exe").is_none());
        assert!(rule(" \"\" ", "main").check().is_err());
    }
}
