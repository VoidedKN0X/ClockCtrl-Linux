// SPDX-License-Identifier: GPL-3.0-only
//! The login screen's volume while something rings there: the one set in ClockCtrl, afterwards the old one again. The
//! login screen's user can't read the phone's keys, so a volume key is noticed by what it does: the volume moves by a
//! step that isn't ours.

use std::os::unix::fs::DirBuilderExt;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::thread::JoinHandle;
use std::time::Duration;

use crate::svc::system::{current_volume, wpctl};

const SINK: &str = "@DEFAULT_AUDIO_SINK@";
/// Never quite at the end, so that "louder" moves it too.
const TOP: i32 = 98;
/// The keys move it by 5 or 6 in 100. A larger jump is another sink: headphones were plugged in or out.
const STEP: f64 = 0.11;
const LOOK: Duration = Duration::from_millis(300);

/// One at a time: the next ring starts from the volume the last one has put back.
static ONE: Mutex<()> = Mutex::new(());

pub struct Loud {
    quit: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

/// The volume from before, for a start after this was cut off: "OLD MUTED SET".
/// (Made here and not by the unit: with a folder that can't be made systemd wouldn't start this at all, and nothing would ring.)
fn file() -> PathBuf {
    let dir = gtk::glib::user_state_dir().join("clockctrl");
    let _ = std::fs::DirBuilder::new().recursive(true).mode(0o700).create(&dir);
    dir.join("volume")
}

fn set(volume: &str, muted: bool) -> bool {
    wpctl(&["set-volume", SINK, volume]).is_some() && wpctl(&["set-mute", SINK, if muted { "1" } else { "0" }]).is_some()
}

fn number(v: &str) -> Option<f64> {
    v.parse().ok().filter(|v: &f64| (0.0..=2.0).contains(v))
}

/// "0.40 0 0.80": the volume and mute from before, and what it was set to.
fn read(text: &str) -> Option<(String, bool, String)> {
    let v: Vec<&str> = text.split_whitespace().collect();
    let [old, muted, set] = v[..] else { return None };
    (number(old).is_some() && number(set).is_some() && ["0", "1"].contains(&muted)).then(|| (old.into(), muted == "1", set.into()))
}

/// At the start: puts back what a ring that was cut off left behind, unless the volume was changed since.
pub fn put_back() {
    let file = file();
    let Some((old, muted, was)) = std::fs::read_to_string(&file).ok().and_then(|t| read(&t)) else { return };
    let _ = std::thread::Builder::new().name("volume".into()).spawn(move || {
        let _one = ONE.lock();
        // (The sound service may still be starting.)
        for _ in 0..20 {
            match current_volume(&wpctl) {
                Some((v, _)) if v != was || set(&old, muted) => {
                    let _ = std::fs::remove_file(&file);
                    return;
                }
                _ => std::thread::sleep(Duration::from_secs(1)),
            }
        }
    });
}

#[derive(Debug, PartialEq)]
enum Moved {
    No,
    Key,
    /// Another sink: that is what is compared with from now on.
    Other,
}

fn moved(before: &(String, bool), now: &(String, bool)) -> Moved {
    if before == now {
        return Moved::No;
    }
    match (number(&before.0), number(&now.0)) {
        (Some(a), Some(b)) if (a - b).abs() <= STEP => Moved::Key,
        _ => Moved::Other,
    }
}

impl Loud {
    /// [percent] 0: the volume stays as it is. The second part says when the volume is set. [key] is called once, from
    /// another thread.
    pub fn start(percent: i32, key: impl FnOnce() + Send + 'static) -> (Loud, Receiver<()>) {
        let quit = Arc::new(AtomicBool::new(false));
        let (ready, told) = channel();
        let q = quit.clone();
        let thread = std::thread::Builder::new()
            .name("volume".into())
            .spawn(move || {
                let _one = ONE.lock();
                let mut key = Some(key);
                let mut old: Option<(String, bool)> = None;
                let mut seen: Option<(String, bool)> = None;
                while !q.load(Ordering::SeqCst) {
                    match current_volume(&wpctl) {
                        // The sound service isn't there (yet).
                        None => {}
                        Some(now) if seen.is_none() => {
                            if percent > 0 {
                                let to = format!("{:.2}", f64::from(percent.clamp(1, TOP)) / 100.0);
                                let _ = std::fs::write(file(), format!("{} {} {to}\n", now.0, u8::from(now.1)));
                                set(&to, false);
                                old = Some(now);
                                seen = current_volume(&wpctl);
                            } else {
                                seen = Some(now);
                            }
                            let _ = ready.send(());
                        }
                        Some(now) => {
                            let before = seen.replace(now.clone()).unwrap_or_else(|| now.clone());
                            if moved(&before, &now) == Moved::Key
                                && let Some(k) = key.take()
                            {
                                k();
                            }
                        }
                    }
                    std::thread::sleep(LOOK);
                }
                // A key only meant "be quiet", so the old volume comes back all the same.
                if let Some((v, muted)) = old
                    && set(&v, muted)
                {
                    let _ = std::fs::remove_file(file());
                }
            })
            .ok();
        (Loud { quit, thread }, told)
    }

    /// Waits until the volume is back, for when this program ends.
    pub fn end(mut self) {
        self.quit.store(true, Ordering::SeqCst);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

impl Drop for Loud {
    fn drop(&mut self) {
        self.quit.store(true, Ordering::SeqCst);
    }
}

#[cfg(test)]
#[test]
fn a_key_is_told_from_another_sink() {
    let v = |v: &str, m: bool| (v.to_string(), m);
    assert_eq!(moved(&v("0.80", false), &v("0.80", false)), Moved::No);
    assert_eq!(moved(&v("0.80", false), &v("0.75", false)), Moved::Key);
    assert_eq!(moved(&v("0.98", false), &v("1.00", false)), Moved::Key);
    assert_eq!(moved(&v("0.80", false), &v("0.80", true)), Moved::Key);
    assert_eq!(moved(&v("0.80", false), &v("0.40", false)), Moved::Other);
    assert_eq!(read("0.40 1 0.80\n"), Some(("0.40".into(), true, "0.80".into())));
    for bad in ["", "0.4 0", "-1 0 0.8", "0.4 2 0.8", "a 0 0.8", "0.4 0 9"] {
        assert_eq!(read(bad), None, "{bad}");
    }
}
