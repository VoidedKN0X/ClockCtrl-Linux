// SPDX-License-Identifier: GPL-3.0-only
//! ClockCtrl's settings (AppSettings.kt), in ~/.config/clockctrl/settings.json. The alarm and
//! timer settings live with the alarms (model::ClockData), as on Android.

use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use crate::data::paths;

/// The first day of the week in the alarm editor.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Default)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum WeekStart {
    #[default]
    Phone,
    Monday,
    Saturday,
    Sunday,
}

impl WeekStart {
    pub const ALL: [WeekStart; 4] = [WeekStart::Phone, WeekStart::Monday, WeekStart::Saturday, WeekStart::Sunday];
    pub fn name(self) -> &'static str {
        match self {
            WeekStart::Phone => "PHONE",
            WeekStart::Monday => "MONDAY",
            WeekStart::Saturday => "SATURDAY",
            WeekStart::Sunday => "SUNDAY",
        }
    }
    pub fn of(name: &str) -> Option<WeekStart> {
        Self::ALL.into_iter().find(|w| w.name() == name)
    }
    /// The ISO day the week starts on.
    pub fn first_day(self) -> i32 {
        match self {
            WeekStart::Phone => crate::data::tz::phone_first_day(),
            WeekStart::Monday => 1,
            WeekStart::Saturday => 6,
            WeekStart::Sunday => 7,
        }
    }
}

/// Seconds away before the app lock asks again; -1 = only when the app restarts.
pub const LOCK_TIMEOUTS: [i64; 6] = [0, 60, 300, 900, 3600, -1];

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    pub week_start: WeekStart,
    /// Seconds on the clock tab.
    pub show_seconds: bool,
    pub lock_timeout: i64,
    /// System, Light, Dark or Black.
    pub theme: String,
    /// "Colour from wallpaper" (on by default since Ctrl Island): the tones come from the phone's
    /// accent colour instead of ClockCtrl's teal. A new key, so the old switch (off by default
    /// before) doesn't carry over, as on Android.
    pub wallpaper_colour: bool,
    pub reduce_transparency: bool,
    /// "Run in the background": ClockCtrl starts at login and keeps running with the window closed,
    /// so alarms and timers ring (on by default, like Android, where alarms always ring).
    pub run_in_background: bool,
    /// "Ring before the first unlock": after a restart of the phone, at the login screen (svc::login).
    pub ring_before_unlock: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { week_start: WeekStart::Phone, show_seconds: false, lock_timeout: 0, theme: "system".into(), wallpaper_colour: true, reduce_transparency: false, run_in_background: true, ring_before_unlock: true }
    }
}

static CACHE: Mutex<Option<Settings>> = Mutex::new(None);

pub fn path() -> std::path::PathBuf {
    paths::config_dir().join("settings.json")
}

pub fn load() -> Settings {
    let mut c = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(s) = c.as_ref() {
        return s.clone();
    }
    let mut s: Settings = crate::intact::load(&path());
    if !LOCK_TIMEOUTS.contains(&s.lock_timeout) {
        s.lock_timeout = 0;
    }
    *c = Some(s.clone());
    s
}

/// Saves a change; returns the settings after it. A failing disk drops the change from the file (which is said,
/// saved.rs) but never closes the app.
pub fn update(f: impl FnOnce(&mut Settings)) -> Settings {
    change(f).0
}

/// As [update], and whether it was saved.
pub fn change(f: impl FnOnce(&mut Settings)) -> (Settings, bool) {
    let mut s = load();
    f(&mut s);
    *CACHE.lock().unwrap_or_else(|e| e.into_inner()) = Some(s.clone());
    let ok = crate::saved::json(&s, |b| crate::intact::write(&path(), b));
    (s, ok)
}

/// Back to the defaults ("Forgot PIN?": the alarms, timers and cities are kept).
pub fn reset() -> bool {
    if !erase(&path()) {
        return false;
    }
    *CACHE.lock().unwrap_or_else(|e| e.into_inner()) = Some(Settings::default());
    true
}

/// [file] and what was set aside of it are off the disk. False: something is still there.
fn erase(file: &std::path::Path) -> bool {
    let gone = std::fs::remove_file(file).is_ok() || file.symlink_metadata().is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound);
    gone && file.parent().is_none_or(crate::intact::forget)
}

#[cfg(test)]
mod reset_tests {
    use super::*;

    #[test]
    fn settings_that_cannot_be_deleted_are_told() {
        // (Root may do everything: this thread becomes a user without rights.)
        if unsafe { libc::geteuid() } == 0 {
            unsafe { libc::syscall(libc::SYS_setfsuid, 65534) };
        }
        use std::os::unix::fs::PermissionsExt;
        let d = std::env::temp_dir().join(format!("reset-clock-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let f = d.join("settings.json");
        std::fs::write(&f, "{}").unwrap();
        std::fs::set_permissions(&d, std::fs::Permissions::from_mode(0o500)).unwrap();
        assert!(std::fs::write(d.join("x"), "x").is_err(), "the folder can be written, so this proves nothing");
        assert!(!erase(&f));
        std::fs::set_permissions(&d, std::fs::Permissions::from_mode(0o700)).unwrap();
        assert!(erase(&f) && !f.exists());
        // Nothing there is fine too.
        assert!(erase(&f));
        let _ = std::fs::remove_dir_all(&d);
    }
}
