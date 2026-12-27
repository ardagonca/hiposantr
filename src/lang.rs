//! Interface language. Both texts stand side by side in `t!("Türkçe", "English", args…)`.
use std::sync::atomic::{AtomicBool, Ordering};

static ENGLISH: AtomicBool = AtomicBool::new(false);

macro_rules! t {
    ($tr:literal, $en:literal $(, $($arg:tt)*)?) => {
        if crate::lang::english() {
            format!($en $(, $($arg)*)?)
        } else {
            format!($tr $(, $($arg)*)?)
        }
    };
}

pub fn english() -> bool {
    ENGLISH.load(Ordering::Relaxed)
}

pub fn set(english: bool) {
    ENGLISH.store(english, Ordering::Relaxed);
}

#[link(name = "kernel32")]
extern "system" {
    fn GetUserDefaultUILanguage() -> u16;
}

fn file() -> Option<std::path::PathBuf> {
    Some(crate::catalog::data_dir().ok()?.join("language.txt"))
}

/// The saved choice, or else Turkish on a Turkish Windows and English on any other.
pub fn load() {
    let saved = file().and_then(|file| std::fs::read_to_string(file).ok());
    set(match saved.as_deref().map(str::trim) {
        Some("tr") => false,
        Some("en") => true,
        // SAFETY: takes no arguments and only returns a number. The low ten bits are the
        // primary language; 0x1f is Turkish.
        _ => (unsafe { GetUserDefaultUILanguage() } & 0x3ff) != 0x1f,
    });
}

/// Failing to save only means that the choice is asked from Windows again.
pub fn save() {
    if let Some(file) = file() {
        let _ = std::fs::write(file, if english() { "en" } else { "tr" });
    }
}
