//! Runs one command as administrator; the system itself asks for confirmation.
//! Запускает одну команду от имени администратора; подтверждение спрашивает сама система.

use anyhow::{bail, Context, Result};

/// `wait` seconds; None returns at once. / `wait` — секунды ожидания; None — не ждать.
#[cfg(windows)]
pub fn run(program: &str, args: &[&str], wait: Option<u32>) -> Result<()> {
    use windows::{
        core::{w, HSTRING, PCWSTR},
        Win32::{
            Foundation::{CloseHandle, WAIT_OBJECT_0},
            System::Threading::{GetExitCodeProcess, WaitForSingleObject},
            UI::{
                Shell::{ShellExecuteExW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW},
                WindowsAndMessaging::SW_HIDE,
            },
        },
    };
    if args.iter().any(|a| a.contains('"')) {
        bail!("invalid argument");
    }
    let line: Vec<_> = args.iter().map(|a| format!("\"{}\"", a.trim_end_matches('\\'))).collect();
    let (file, line) = (HSTRING::from(program), HSTRING::from(line.join(" ")));
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS,
        lpVerb: w!("runas"),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(line.as_ptr()),
        nShow: SW_HIDE.0,
        ..Default::default()
    };
    let mut code = 1;
    // SAFETY: the strings outlive the call, and we close the process handle.
    // SAFETY: строки живут до конца вызова, дескриптор процесса закрываем сами.
    unsafe {
        ShellExecuteExW(&mut info).context(s!("elevation was not confirmed", "подтверждение не получено"))?;
        if let Some(seconds) = wait {
            let done = WaitForSingleObject(info.hProcess, seconds * 1000) == WAIT_OBJECT_0;
            let _ = GetExitCodeProcess(info.hProcess, &mut code);
            if done && code != 0 {
                let _ = CloseHandle(info.hProcess);
                bail!("{}", t!("the administrator command failed (code {code})", "команда администратора не выполнена (код {code})"));
            }
        }
        let _ = CloseHandle(info.hProcess);
    }
    Ok(())
}

#[cfg(not(windows))]
pub fn run(program: &str, args: &[&str], wait: Option<u32>) -> Result<()> {
    use std::process::Command;
    let root = Command::new("id").arg("-u").output().is_ok_and(|o| o.stdout.trim_ascii() == b"0");
    let mut cmd;
    if root {
        // Already an administrator, nothing to ask. / Права уже есть, спрашивать нечего.
        cmd = Command::new(program);
        cmd.args(args);
    } else if cfg!(target_os = "macos") {
        let quote = |s: &str| format!("'{}'", s.replace('\'', r"'\''"));
        let line = std::iter::once(program).chain(args.iter().copied()).map(quote).collect::<Vec<_>>().join(" ");
        let line = if wait.is_none() { format!("{line} >/dev/null 2>&1 &") } else { line };
        let script = line.replace('\\', r"\\").replace('"', "\\\"");
        cmd = Command::new("osascript");
        cmd.arg("-e").arg(format!("do shell script \"{script}\" with administrator privileges"));
    } else {
        cmd = Command::new("pkexec");
        cmd.arg(program).args(args);
    }
    let mut child = cmd.spawn().context(s!("could not ask for administrator rights", "не удалось запросить права администратора"))?;
    if wait.is_some() || (cfg!(target_os = "macos") && !root) {
        if !child.wait()?.success() {
            bail!("{}", s!("elevation was not confirmed", "подтверждение не получено"));
        }
    } else {
        std::thread::spawn(move || child.wait());
    }
    Ok(())
}
