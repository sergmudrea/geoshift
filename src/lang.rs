//! Interface language: English or Russian. / Язык интерфейса: английский или русский.

use std::sync::atomic::{AtomicBool, Ordering};

static RU: AtomicBool = AtomicBool::new(false);

pub fn ru() -> bool {
    RU.load(Ordering::Relaxed)
}

pub fn set(code: &str) {
    RU.store(code.starts_with("ru"), Ordering::Relaxed);
}

pub fn code() -> &'static str {
    if ru() { "ru" } else { "en" }
}

/// GEOSHIFT_LANG, then the system language. / GEOSHIFT_LANG, затем язык системы.
pub fn detect() {
    let env = std::env::var("GEOSHIFT_LANG").ok();
    #[cfg(windows)]
    let system = {
        // SAFETY: no arguments, no pointers. / Без аргументов и указателей.
        let id = unsafe { windows::Win32::Globalization::GetUserDefaultUILanguage() };
        Some(if id & 0x3ff == 0x19 { "ru".to_string() } else { "en".to_string() })
    };
    #[cfg(not(windows))]
    let system = std::env::var("LANG").ok();
    set(&env.or(system).unwrap_or_default());
}

/// Fixed text. / Постоянный текст.
#[macro_export]
macro_rules! s {
    ($en:literal, $ru:literal) => {
        if $crate::lang::ru() { $ru } else { $en }
    };
}

/// Formatted text. / Текст с подстановкой.
#[macro_export]
macro_rules! t {
    ($en:literal, $ru:literal $($args:tt)*) => {
        if $crate::lang::ru() { format!($ru $($args)*) } else { format!($en $($args)*) }
    };
}
