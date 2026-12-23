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

/// GEOSHIFT_LANG, then the choice made in the panel, otherwise English.
/// GEOSHIFT_LANG, затем выбор, сделанный в панели, иначе английский.
pub fn detect() {
    let chosen = || {
        let text = std::fs::read_to_string(crate::data_dir().join("config.json")).ok()?;
        serde_json::from_str::<serde_json::Value>(&text).ok()?["lang"].as_str().map(String::from)
    };
    set(&std::env::var("GEOSHIFT_LANG").ok().or_else(chosen).unwrap_or_default());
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
