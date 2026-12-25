// SPDX-License-Identifier: GPL-3.0-only
//! The phone's services ClockCtrl uses while something rings (Android's wake locks, alarm
//! volume, vibrator and screen brightness): systemd-logind inhibitors, the speaker volume
//! (WirePlumber's wpctl), feedbackd vibration, the lock screen state and the backlight.

use std::cell::RefCell;
use std::os::fd::OwnedFd;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use gtk::gio;
use gtk::prelude::*;

use crate::svc::feedback::Signal;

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

enum Volume {
    /// The speaker at this many percent; it's said back when that is done.
    Raise(i32, Sender<()>),
    Restore(Sender<()>),
}

/// The thread that sets the volume, one thing after the other: PipeWire may be slow to answer, or not answer at all.
static VOLUME: OnceLock<Mutex<Sender<Volume>>> = OnceLock::new();

fn volume(what: Volume) {
    let tx = VOLUME.get_or_init(|| {
        let (tx, rx) = channel();
        let _ = std::thread::Builder::new().name("volume".into()).spawn(move || {
            // The speaker volume and mute from before the ring, and what ClockCtrl set.
            let mut saved: Option<(String, bool, String)> = None;
            while let Ok(v) = rx.recv() {
                let done = match v {
                    Volume::Raise(percent, done) => {
                        if saved.is_none() {
                            saved = raise(percent);
                        }
                        done
                    }
                    Volume::Restore(done) => {
                        if let Some(s) = saved.take() {
                            restore(s);
                        }
                        done
                    }
                };
                let _ = done.send(());
            }
        });
        Mutex::new(tx)
    });
    let _ = tx.lock().unwrap_or_else(|e| e.into_inner()).send(what);
}

/// wpctl's answer; none after 2 s.
fn wpctl(args: &[&str]) -> Option<String> {
    answer(std::process::Command::new("wpctl").args(args), Duration::from_secs(2))
}

/// What [c] prints, when it ends well within [limit]. After that it is stopped.
fn answer(c: &mut std::process::Command, limit: Duration) -> Option<String> {
    use std::io::Read;
    let mut p = c.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null()).spawn().ok()?;
    let since = Instant::now();
    let ended = loop {
        match p.try_wait() {
            Ok(Some(s)) => break s,
            Ok(None) if since.elapsed() < limit => std::thread::sleep(Duration::from_millis(5)),
            _ => {
                let _ = p.kill();
                let _ = p.wait();
                return None;
            }
        }
    };
    let mut out = String::new();
    p.stdout.take()?.read_to_string(&mut out).ok()?;
    ended.success().then_some(out)
}

/// "Volume: 0.40 [MUTED]" → ("0.40", true)
fn current_volume() -> Option<(String, bool)> {
    let s = wpctl(&["get-volume", "@DEFAULT_AUDIO_SINK@"])?;
    let v = s.split_whitespace().nth(1)?.to_string();
    Some((v, s.contains("[MUTED]")))
}

fn raise(percent: i32) -> Option<(String, bool, String)> {
    let (old, muted) = current_volume()?;
    let target = format!("{:.2}", percent.clamp(1, 100) as f64 / 100.0);
    let _ = wpctl(&["set-mute", "@DEFAULT_AUDIO_SINK@", "0"]);
    let _ = wpctl(&["set-volume", "@DEFAULT_AUDIO_SINK@", &target]);
    let now = current_volume().map(|(v, _)| v).unwrap_or(target);
    Some((old, muted, now))
}

fn restore((old, muted, set): (String, bool, String)) {
    if current_volume().is_some_and(|(v, _)| v == set) {
        let _ = wpctl(&["set-volume", "@DEFAULT_AUDIO_SINK@", &old]);
        if muted {
            let _ = wpctl(&["set-mute", "@DEFAULT_AUDIO_SINK@", "1"]);
        }
    }
}

/// The speaker at [percent] (and unmuted) while ringing; the old volume comes back afterwards. What it returns says
/// when that is done.
pub fn raise_volume(percent: i32) -> Option<Receiver<()>> {
    if percent <= 0 {
        return None;
    }
    let (tx, rx) = channel();
    volume(Volume::Raise(percent, tx));
    Some(rx)
}

/// Puts the volume back, unless it was changed by hand while ringing.
pub fn restore_volume() {
    if VOLUME.get().is_some() {
        volume(Volume::Restore(channel().0));
    }
}

/// When ClockCtrl quits: the volume is put back before the process ends.
pub fn restore_volume_now() {
    if VOLUME.get().is_some() {
        let (tx, rx) = channel();
        volume(Volume::Restore(tx));
        let _ = rx.recv_timeout(Duration::from_secs(3));
    }
}

#[cfg(test)]
#[test]
fn a_program_that_hangs_is_not_waited_for() {
    let sh = |c: &str| answer(std::process::Command::new("sh").args(["-c", c]), Duration::from_millis(400));
    assert_eq!(sh("echo 0.40"), Some("0.40\n".into()));
    assert_eq!(sh("echo no; exit 3"), None);
    let t = Instant::now();
    assert_eq!(sh("exec sleep 20"), None);
    assert!(t.elapsed() < Duration::from_secs(5));
}

// ---------- Vibration (feedbackd) ----------

thread_local! {
    static VIBRATING: RefCell<Option<Signal>> = const { RefCell::new(None) };
}

/// The alarm vibration until [stop_vibration], or [seconds] (feedbackd's alarm-clock-elapsed, vibration only).
pub fn start_vibration(seconds: i32) {
    let s = Signal::start(crate::APP_ID, "alarm-clock-elapsed", &[("profile", "quiet".to_variant()), ("important", true.to_variant())], seconds);
    VIBRATING.with(|v| v.replace(Some(s)));
}

pub fn stop_vibration() {
    VIBRATING.with(|v| v.take());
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
