// SPDX-License-Identifier: GPL-3.0-only
//! Waking the phone from suspend for the next alarm or timer (Android's setAlarmClock /
//! RTC_WAKEUP). Only root can program the phone's wake-up clock, so ClockCtrl writes the time it
//! needs, as a plain number, to ~/.local/state/clockctrl/wake-at; the optional wake helper
//! (installed once with sudo by install.sh: a systemd path unit and a short script, see
//! data/wake/; or, with the clockctrl package, the per-user units clockctrl-wake@<user>.path) reads
//! that one number and sets a systemd timer with WakeSystem=true. Everything else runs as you.

use std::cell::Cell;

use crate::data::paths;

/// Woken this much early, so the phone is up when the time comes.
const LEAD_S: i64 = 3;

thread_local! {
    static WRITTEN: Cell<i64> = const { Cell::new(-1) };
}

/// The phone should be awake at [at_ms] (None: nothing to wake for).
pub fn set(at_ms: Option<i64>) {
    let secs = at_ms.map(|ms| ms.div_euclid(1000) - LEAD_S).unwrap_or(0).max(0);
    if WRITTEN.with(|w| w.get()) == secs {
        return;
    }
    let path = paths::state_dir().join("wake-at");
    if paths::write_atomic(&path, format!("{secs}\n").as_bytes()).is_ok() {
        WRITTEN.with(|w| w.set(secs));
    }
}

/// The time ClockCtrl last waited for (ms), as it was left by the run before this one.
pub fn last() -> Option<i64> {
    let secs: i64 = std::fs::read_to_string(paths::state_dir().join("wake-at")).ok()?.trim().parse().ok()?;
    (secs > 0).then_some((secs + LEAD_S) * 1000)
}

/// The wake helper is installed and switched on.
pub fn helper_installed() -> bool {
    let wants = std::path::Path::new("/etc/systemd/system/paths.target.wants");
    (std::path::Path::new("/etc/systemd/system/clockctrl-wake.path").exists() && wants.join("clockctrl-wake.path").exists())
        || wants.join(format!("clockctrl-wake@{}.path", gtk::glib::user_name().to_string_lossy())).exists()
}

/// Installed from the clockctrl package (in /usr) rather than with install.sh.
pub fn packaged() -> bool {
    std::env::current_exe().is_ok_and(|p| p.starts_with("/usr/"))
}
