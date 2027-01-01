// SPDX-License-Identifier: GPL-3.0-only
//! The phone's services ClockCtrl uses while something rings (Android's wake locks, alarm
//! volume, vibrator and screen brightness): systemd-logind inhibitors, the speaker volume
//! (WirePlumber's wpctl), feedbackd vibration, the lock screen state and the backlight.

use std::cell::RefCell;
use std::os::fd::OwnedFd;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use gtk::gio;
use gtk::prelude::*;

use crate::svc::motor;
use crate::svc::vibrate::Vibration;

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
            keep_volume(&rx, &wpctl, Duration::from_secs(5));
        });
        Mutex::new(tx)
    });
    let _ = tx.lock().unwrap_or_else(|e| e.into_inner()).send(what);
}

pub type Wpctl<'a> = &'a dyn Fn(&[&str]) -> Option<String>;

/// Does what's asked. When the old volume can't be put back because nothing answers, it's tried again every [pause],
/// for a few minutes.
fn keep_volume(rx: &Receiver<Volume>, wpctl: Wpctl, pause: Duration) {
    // The speaker volume and mute from before the ring, and what ClockCtrl set.
    let mut saved: Option<(String, bool, String)> = None;
    let mut tries = 0;
    let back = |saved: &mut Option<(String, bool, String)>| {
        if saved.as_ref().is_some_and(|s| restore(wpctl, s)) {
            *saved = None;
        }
    };
    loop {
        let what = if tries > 0 { rx.recv_timeout(pause) } else { rx.recv().map_err(|_| RecvTimeoutError::Disconnected) };
        match what {
            Ok(Volume::Raise(percent, done)) => {
                if tries > 0 {
                    back(&mut saved);
                    tries = 0;
                    // Still not put back: what was there before the first ring stays the one to go back to.
                    if let Some(s) = saved.as_mut()
                        && let Some((_, _, now)) = raise(wpctl, percent)
                    {
                        s.2 = now;
                    }
                }
                if saved.is_none() {
                    saved = raise(wpctl, percent);
                }
                let _ = done.send(());
            }
            Ok(Volume::Restore(done)) => {
                back(&mut saved);
                tries = if saved.is_some() { 60 } else { 0 };
                let _ = done.send(());
            }
            Err(RecvTimeoutError::Timeout) => {
                back(&mut saved);
                tries = if saved.is_some() { tries - 1 } else { 0 };
                if tries == 0 {
                    saved = None;
                }
            }
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

/// wpctl's answer; none after 2 s.
pub fn wpctl(args: &[&str]) -> Option<String> {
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
pub fn current_volume(wpctl: Wpctl) -> Option<(String, bool)> {
    let s = wpctl(&["get-volume", "@DEFAULT_AUDIO_SINK@"])?;
    let v = s.split_whitespace().nth(1)?.to_string();
    Some((v, s.contains("[MUTED]")))
}

fn raise(wpctl: Wpctl, percent: i32) -> Option<(String, bool, String)> {
    let (old, muted) = current_volume(wpctl)?;
    let target = format!("{:.2}", percent.clamp(1, 100) as f64 / 100.0);
    let _ = wpctl(&["set-mute", "@DEFAULT_AUDIO_SINK@", "0"]);
    let _ = wpctl(&["set-volume", "@DEFAULT_AUDIO_SINK@", &target]);
    let now = current_volume(wpctl).map(|(v, _)| v).unwrap_or(target);
    Some((old, muted, now))
}

/// False when nothing answered: the volume may still be the one ClockCtrl set.
fn restore(wpctl: Wpctl, (old, muted, set): &(String, bool, String)) -> bool {
    match current_volume(wpctl) {
        None => false,
        // (Muted before: that first, so that a volume that isn't put back can be told from a changed one.)
        Some((v, _)) if v == *set => (!muted || wpctl(&["set-mute", "@DEFAULT_AUDIO_SINK@", "1"]).is_some()) && wpctl(&["set-volume", "@DEFAULT_AUDIO_SINK@", old]).is_some(),
        Some(_) => true,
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
fn the_old_volume_comes_back_later() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    // A speaker at 0.40, muted, behind a service that can stop answering.
    let (speaker, silent) = (Arc::new(Mutex::new(("0.40".to_string(), true))), Arc::new(AtomicBool::new(false)));
    let (s, off) = (speaker.clone(), silent.clone());
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let fake = |a: &[&str]| {
            if off.load(Ordering::SeqCst) {
                return None;
            }
            let mut s = s.lock().unwrap();
            match a[0] {
                "set-volume" => s.0 = a[2].to_string(),
                "set-mute" => s.1 = a[2] == "1",
                _ => {}
            }
            Some(format!("Volume: {}{}\n", s.0, if s.1 { " [MUTED]" } else { "" }))
        };
        keep_volume(&rx, &fake, Duration::from_millis(20));
    });
    let ask = |f: fn(Sender<()>) -> Volume| {
        let (d, done) = channel();
        tx.send(f(d)).unwrap();
        done.recv().unwrap();
    };
    let is = |v: &str, m: bool| *speaker.lock().unwrap() == (v.to_string(), m);
    let raise: fn(Sender<()>) -> Volume = |d| Volume::Raise(80, d);
    ask(raise);
    assert!(is("0.80", false));
    silent.store(true, Ordering::SeqCst);
    ask(Volume::Restore);
    assert!(is("0.80", false));
    // The next alarm rings meanwhile: 0.80 isn't taken for the volume from before.
    ask(raise);
    ask(Volume::Restore);
    silent.store(false, Ordering::SeqCst);
    let t = Instant::now();
    while !is("0.40", true) && t.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(is("0.40", true));
    // Changed by hand while it rings: that stays.
    ask(raise);
    speaker.lock().unwrap().0 = "0.55".into();
    ask(Volume::Restore);
    assert!(is("0.55", false));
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
    static VIBRATING: RefCell<Option<(Vibration, Option<motor::Full>)>> = const { RefCell::new(None) };
}

/// The alarm vibration until [stop_vibration], or [seconds], with the motor at 100 %.
pub fn start_vibration(seconds: i32) {
    // The old one ends first: feedbackd ends whatever pattern runs.
    stop_vibration();
    let full = motor::Full::start();
    let s = Vibration::start(seconds);
    VIBRATING.with(|v| v.replace(Some((s, full))));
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
