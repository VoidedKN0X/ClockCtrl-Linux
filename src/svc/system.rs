// SPDX-License-Identifier: GPL-3.0-only
//! The phone's services ClockCtrl uses while something rings (Android's wake locks, alarm
//! volume, vibrator and screen brightness): systemd-logind inhibitors, the speaker volume
//! (WirePlumber's wpctl), feedbackd vibration, the lock screen state and the backlight.

use std::cell::{Cell, RefCell};
use std::os::fd::OwnedFd;

use gtk::gio;
use gtk::glib;
use gtk::prelude::*;

const LOGIN1: &str = "org.freedesktop.login1";

fn system_bus() -> Option<gio::DBusConnection> {
    gio::bus_get_sync(gio::BusType::System, gio::Cancellable::NONE).ok()
}

fn session_bus() -> Option<gio::DBusConnection> {
    gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE).ok()
}

/// A logind inhibitor; released when dropped.
pub struct Inhibitor(#[allow(dead_code)] OwnedFd);

/// Keeps the phone from sleeping (and, with [idle], the screen from going off) until dropped.
pub fn inhibit(idle: bool, why: &str) -> Option<Inhibitor> {
    let conn = system_bus()?;
    let what = if idle { "sleep:idle" } else { "sleep" };
    let (_, fds) = match conn.call_with_unix_fd_list_sync(Some(LOGIN1), "/org/freedesktop/login1", "org.freedesktop.login1.Manager", "Inhibit", Some(&(what, "ClockCtrl", why, "block").to_variant()), None, gio::DBusCallFlags::NONE, 3000, gio::UnixFDList::NONE, gio::Cancellable::NONE) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("clockctrl: no sleep inhibitor: {e}");
            return None;
        }
    };
    let fd = fds?.get(0).ok()?;
    Some(Inhibitor(fd))
}

/// Calls [f] after the phone wakes from suspend (logind's PrepareForSleep(false)).
pub fn on_resume(f: impl Fn() + 'static) {
    let Some(conn) = system_bus() else { return };
    #[allow(deprecated)]
    conn.signal_subscribe(Some(LOGIN1), Some("org.freedesktop.login1.Manager"), Some("PrepareForSleep"), Some("/org/freedesktop/login1"), None, gio::DBusSignalFlags::NONE, move |_, _, _, _, _, p| {
        if p.get::<(bool,)>().is_some_and(|(going,)| !going) {
            f();
        }
    });
}

/// The screen is locked (Phosh's lock screen shows, or the screen is off and locked).
pub fn screen_locked() -> bool {
    let Some(conn) = session_bus() else { return false };
    conn.call_sync(Some("org.gnome.ScreenSaver"), "/org/gnome/ScreenSaver", "org.gnome.ScreenSaver", "GetActive", None, None, gio::DBusCallFlags::NONE, 1000, gio::Cancellable::NONE)
        .ok()
        .and_then(|v| v.get::<(bool,)>())
        .map(|(a,)| a)
        .unwrap_or(false)
}

// ---------- Alarm volume ----------

thread_local! {
    /// The speaker volume and mute from before the ring, and what ClockCtrl set.
    static SAVED_VOLUME: RefCell<Option<(String, bool, String)>> = const { RefCell::new(None) };
}

fn wpctl(args: &[&str]) -> Option<String> {
    let out = std::process::Command::new("wpctl").args(args).stderr(std::process::Stdio::null()).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).to_string())
}

/// "Volume: 0.40 [MUTED]" → ("0.40", true)
fn current_volume() -> Option<(String, bool)> {
    let s = wpctl(&["get-volume", "@DEFAULT_AUDIO_SINK@"])?;
    let v = s.split_whitespace().nth(1)?.to_string();
    Some((v, s.contains("[MUTED]")))
}

/// The speaker at [percent] (and unmuted) while ringing; the old volume comes back afterwards.
pub fn raise_volume(percent: i32) {
    if percent <= 0 || SAVED_VOLUME.with(|s| s.borrow().is_some()) {
        return;
    }
    let Some((old, muted)) = current_volume() else { return };
    let target = format!("{:.2}", percent.clamp(1, 100) as f64 / 100.0);
    let _ = wpctl(&["set-mute", "@DEFAULT_AUDIO_SINK@", "0"]);
    let _ = wpctl(&["set-volume", "@DEFAULT_AUDIO_SINK@", &target]);
    let now = current_volume().map(|(v, _)| v).unwrap_or(target);
    SAVED_VOLUME.with(|s| s.replace(Some((old, muted, now))));
}

/// Puts the volume back, unless it was changed by hand while ringing.
pub fn restore_volume() {
    let Some((old, muted, set)) = SAVED_VOLUME.with(|s| s.borrow_mut().take()) else { return };
    if current_volume().is_some_and(|(v, _)| v == set) {
        let _ = wpctl(&["set-volume", "@DEFAULT_AUDIO_SINK@", &old]);
        if muted {
            let _ = wpctl(&["set-mute", "@DEFAULT_AUDIO_SINK@", "1"]);
        }
    }
}

// ---------- Vibration (feedbackd) ----------

thread_local! {
    static VIBRATING: Cell<u32> = const { Cell::new(0) };
}

/// The alarm vibration until [stop_vibration] (feedbackd's alarm-clock-elapsed, vibration only).
pub fn start_vibration() {
    let Some(conn) = session_bus() else { return };
    let hints = glib::VariantDict::new(None);
    hints.insert("profile", "quiet");
    hints.insert("important", true);
    conn.call(Some("org.sigxcpu.Feedback"), "/org/sigxcpu/Feedback", "org.sigxcpu.Feedback", "TriggerFeedback", Some(&(crate::APP_ID, "alarm-clock-elapsed", hints.end(), 0i32).to_variant()), None, gio::DBusCallFlags::NONE, 2000, gio::Cancellable::NONE, |r| {
        if let Some((id,)) = r.ok().and_then(|v| v.get::<(u32,)>()) {
            VIBRATING.with(|v| v.set(id));
        }
    });
}

pub fn stop_vibration() {
    let id = VIBRATING.with(|v| v.replace(0));
    if id == 0 {
        return;
    }
    if let Some(conn) = session_bus() {
        conn.call(Some("org.sigxcpu.Feedback"), "/org/sigxcpu/Feedback", "org.sigxcpu.Feedback", "EndFeedback", Some(&(id,).to_variant()), None, gio::DBusCallFlags::NONE, 2000, gio::Cancellable::NONE, |_| {});
    }
}

// ---------- Screen brightness (sunrise) ----------

fn backlight() -> Option<(String, u32)> {
    let rd = std::fs::read_dir("/sys/class/backlight").ok()?;
    let e = rd.flatten().next()?;
    let max = std::fs::read_to_string(e.path().join("max_brightness")).ok()?.trim().parse().ok()?;
    Some((e.file_name().to_string_lossy().to_string(), max))
}

pub fn brightness() -> Option<f64> {
    let (name, max) = backlight()?;
    let cur: f64 = std::fs::read_to_string(format!("/sys/class/backlight/{name}/brightness")).ok()?.trim().parse().ok()?;
    Some(cur / max.max(1) as f64)
}

/// The screen's brightness (0..1), through logind (allowed for the active session).
pub fn set_brightness(level: f64) {
    let Some((name, max)) = backlight() else { return };
    let Some(conn) = system_bus() else { return };
    let v = ((level.clamp(0.0, 1.0) * max as f64).round() as u32).max(1);
    conn.call(Some(LOGIN1), "/org/freedesktop/login1/session/auto", "org.freedesktop.login1.Session", "SetBrightness", Some(&("backlight", name, v).to_variant()), None, gio::DBusCallFlags::NONE, 2000, gio::Cancellable::NONE, |_| {});
}
