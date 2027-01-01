// SPDX-License-Identifier: GPL-3.0-only
//! clockctrl-login: rings alarms and timers at the login screen after the phone started, before anyone has logged in.
//! Until then nobody's files can be reached, so ClockCtrl itself can't run.
//!
//! It runs inside the login screen's own session (systemd starts it with Phrog and ends it at the login), as the login
//! screen's user: no root, no network, no home folder. It knows times and nothing else (book.rs): what rings is
//! "Alarm" or "Timer". The phone stays locked. What was stopped or snoozed here is written down for ClockCtrl, which goes
//! on with it after the login.

// Shared with ClockCtrl; not everything in them is used here.
#[allow(dead_code)]
#[path = "../svc"]
mod svc {
    pub mod feedback;
    pub mod motor;
    pub mod sound;
    pub mod system;
    pub mod vibrate;
}
mod book;
mod loud;
mod note;
mod panel;
mod words;

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicI32, Ordering};
use std::time::{Duration, Instant};

use book::{Key, Person, State};
use gtk::prelude::*;
use gtk::{gio, glib};
use panel::Press;
use svc::{motor, sound, system};

pub const APP_ID: &str = "com.vknxworks.ClockCtrl";

fn folder() -> PathBuf {
    #[cfg(feature = "testhooks")]
    if let Some(d) = std::env::var_os("CLOCKCTRL_LOGIN_RUN") {
        return d.into();
    }
    "/run/clockctrl".into()
}

/// What rings now.
struct Ring {
    key: Key,
    timer: bool,
    sum: bool,
    snooze_minutes: i64,
    /// Until then, also when the clock is set meanwhile.
    until: Instant,
    _awake: Option<system::Inhibitor>,
    panel: Option<panel::Panel>,
    _screen: Option<note::ScreenOn>,
    _shell: Shell,
    loud: Option<loud::Loud>,
}

/// The login screen's shell for as long as something rings: whenever it comes (it may start after this, or start again) it
/// gets the notification, and the panel lies on top of it again.
struct Shell {
    watch: Option<gio::WatcherId>,
    again: Option<glib::SourceId>,
}

/// A login screen that was dark is turned on by a notification of this kind, but only for a quarter of a minute, with the
/// buttons on it. A new one before that makes it stay on. (For one that was on there is [note::ScreenOn].)
const LIGHT: Duration = Duration::from_secs(10);

impl Drop for Shell {
    fn drop(&mut self) {
        if let Some(id) = self.watch.take() {
            gio::bus_unwatch_name(id);
        }
        if let Some(id) = self.again.take() {
            id.remove();
        }
    }
}

thread_local! {
    static PEOPLE: RefCell<Vec<Person>> = const { RefCell::new(vec![]) };
    static RINGS: RefCell<Option<Ring>> = const { RefCell::new(None) };
    /// Awake while something is snoozed, or due within a minute.
    static AWAKE: RefCell<Option<system::Inhibitor>> = const { RefCell::new(None) };
    static TIMER: Cell<i32> = const { Cell::new(-1) };
}

fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

/// A small file of numbers.
fn small(path: &Path) -> Option<String> {
    use std::io::Read;
    use std::os::unix::fs::OpenOptionsExt;
    let f = std::fs::OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC | libc::O_NONBLOCK).open(path).ok()?;
    if !f.metadata().ok()?.is_file() {
        return None;
    }
    let mut s = String::new();
    f.take(4096).read_to_string(&mut s).ok()?;
    Some(s)
}

/// Reads who has something due. What was done here is kept, and read from the disk for people not seen before.
fn read_people() {
    let known = PEOPLE.with(|p| p.take());
    let mut people: Vec<Person> = std::fs::read_dir(folder().join("due"))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.file_name().to_str().filter(|n| n.bytes().all(|b| b.is_ascii_digit())).and_then(|n| n.parse().ok()))
        .filter_map(|uid: u32| {
            let due = book::Due::read(&small(&folder().join("due").join(uid.to_string()))?)?;
            let done = match known.iter().find(|k| k.uid == uid) {
                Some(k) => k.done.clone(),
                None => small(&folder().join("done").join(uid.to_string())).map(|s| book::read_done(&s)).unwrap_or_default(),
            };
            Some(Person { uid, due, done })
        })
        .collect();
    people.sort_by_key(|p| p.uid);
    PEOPLE.with(|p| p.replace(people));
}

/// Written down for that person's ClockCtrl.
fn done(key: Key, state: State) {
    let text = PEOPLE.with(|p| {
        let mut p = p.borrow_mut();
        let x = p.iter_mut().find(|x| x.uid == key.0)?;
        x.done.insert(key.1, state);
        Some(book::write_done(&x.done))
    });
    let Some(text) = text else { return };
    let (tmp, file) = (folder().join("done").join(format!(".{}", key.0)), folder().join("done").join(key.0.to_string()));
    if let Err(e) = std::fs::write(&tmp, text).and_then(|_| std::fs::rename(&tmp, &file)) {
        // (It still counts for as long as this runs.)
        eprintln!("clockctrl-login: not written down: {e}");
    }
}

/// Works everything out again: after a press, when something is due, when the list or the clock changed.
fn look() {
    let t = now();
    let plan = PEOPLE.with(|p| book::plan(&p.borrow(), t));
    let current = RINGS.with(|r| r.borrow().as_ref().map(|r| (r.key, r.until)));
    for key in &plan.missed {
        done(*key, State::Missed);
    }
    match (current, plan.ring) {
        (Some((key, _)), Some(k)) if key == k => {}
        (_, Some(k)) => {
            // (One that was ringing is a missed one now: something later is due.)
            if let Some((key, _)) = current {
                done(key, State::Missed);
            }
            ring(k);
        }
        // The clock was set back, or the list was written anew while it rings: it goes on until its time is up.
        (Some((key, until)), None) => {
            let over = PEOPLE.with(|p| p.borrow().iter().find(|x| x.uid == key.0).is_none_or(|x| matches!(x.done.get(&key.1), Some(State::Stopped | State::Missed))));
            if over || Instant::now() >= until {
                quiet();
            }
        }
        (None, None) => {}
    }
    let soon = plan.next.is_some_and(|n| n - t <= 60);
    AWAKE.with(|a| {
        let have = a.borrow().is_some();
        if (soon || plan.snoozed) && !have {
            a.replace(system::inhibit(false, "An alarm or timer is due"));
        } else if !(soon || plan.snoozed) && have {
            a.replace(None);
        }
    });
    arm(plan.next);
    if soon {
        // Let go of the inhibitor again when nothing rings after all.
        glib::timeout_add_seconds_local_once(70, look);
    }
}

fn ring(key: Key) {
    let Some((e, d)) = PEOPLE.with(|p| {
        let p = p.borrow();
        let x = p.iter().find(|x| x.uid == key.0)?;
        Some((x.due.entries.iter().find(|e| e.at == key.1)?.clone(), (x.due.volume, x.due.h24, x.done.get(&key.1).copied())))
    }) else {
        return;
    };
    let (volume, h24, before) = d;
    quiet();
    let since = if let Some(State::Snoozed(until)) = before { until } else { e.at };
    let left = (since + e.ring_minutes * 60 - now()).clamp(1, e.ring_minutes * 60);
    let awake = system::inhibit(true, "An alarm or timer is ringing");
    // An alarm with a sum can't be stopped here: that is done after the login.
    let (snooze, stop) = (!e.timer, e.timer || !e.sum);
    let title = words::t(if e.timer { "Timer" } else { "Alarm" });
    let snooze_text = words::snooze(e.snooze_minutes);
    let look = panel::Look { title: title.into(), snooze: snooze.then_some(snooze_text.clone()), stop: stop.then(|| words::t("Stop").into()), time: words::time, h24 };
    let panel = panel::show(
        look,
        |p| glib::MainContext::default().invoke(move || press(p)),
        |why| eprintln!("clockctrl-login: no panel: {why}"),
    );
    // The notification turns the screen on, and it is what is left where the panel can't be shown.
    let note: Rc<RefCell<Option<note::Note>>> = Rc::default();
    let show = Rc::new(move || {
        note.replace(None);
        note.replace(note::Note::show(title, &words::time(h24), snooze.then_some(&*snooze_text), stop.then_some(words::t("Stop")), press));
    });
    let light = show.clone();
    let again = glib::timeout_add_local(LIGHT, move || {
        light();
        glib::ControlFlow::Continue
    });
    let watch = gio::bus_watch_name(
        gio::BusType::Session,
        note::NAME,
        gio::BusNameWatcherFlags::NONE,
        move |_, _, _| {
            show();
            RINGS.with(|r| {
                if let Some(p) = r.borrow().as_ref().and_then(|r| r.panel.as_ref()) {
                    p.on_top();
                }
            });
        },
        |_, _| {},
    );
    if e.vibrate {
        system::start_vibration(left as i32);
    }
    let loud = e.sound.then(|| {
        let (loud, ready) = loud::Loud::start(volume, || {
            // A volume key: as in ClockCtrl, it snoozes an alarm and stops a timer.
            glib::MainContext::default().invoke(|| press(if RINGS.with(|r| r.borrow().as_ref().is_some_and(|r| r.timer)) { Press::Stop } else { Press::Snooze }))
        });
        let vibrates = e.vibrate;
        // (Always the usual sound: a chosen one lies in the home folder.)
        sound::play(None, e.louder, Some(ready), move || {
            if !vibrates {
                system::start_vibration(left as i32);
            }
        });
        loud
    });
    RINGS.with(|r| r.replace(Some(Ring { key, timer: e.timer, sum: e.sum, snooze_minutes: e.snooze_minutes, until: Instant::now() + Duration::from_secs(left as u64), _awake: awake, panel, _screen: note::ScreenOn::hold(), _shell: Shell { watch: Some(watch), again: Some(again) }, loud })));
    glib::timeout_add_seconds_local_once(left as u32, move || {
        // Nobody was there.
        if RINGS.with(|r| r.borrow().as_ref().is_some_and(|r| r.key == key && Instant::now() + Duration::from_secs(1) >= r.until)) {
            done(key, State::Missed);
            quiet();
            self::look();
        }
    });
}

fn press(p: Press) {
    let Some((key, timer, sum, minutes)) = RINGS.with(|r| r.borrow().as_ref().map(|r| (r.key, r.timer, r.sum, r.snooze_minutes))) else { return };
    let state = match p {
        _ if timer => State::Stopped,
        Press::Stop if !sum => State::Stopped,
        _ => State::Snoozed(now() + minutes * 60),
    };
    done(key, state);
    quiet();
    look();
}

/// Nothing rings any more: the volume and the motor's strength go back, the panel goes.
fn quiet() {
    let was = RINGS.with(|r| r.borrow_mut().take());
    if was.is_some() {
        sound::stop();
        system::stop_vibration();
    }
}

/// A timer on the wall clock, which also goes off when the clock is set or the phone wakes up.
fn wall_clock() {
    let fd = unsafe { libc::timerfd_create(libc::CLOCK_REALTIME, libc::TFD_CLOEXEC) };
    if fd < 0 {
        eprintln!("clockctrl-login: no timer: {}", std::io::Error::last_os_error());
        std::process::exit(1);
    }
    TIMER.set(fd);
    let _ = std::thread::Builder::new().name("wall-clock".into()).spawn(move || {
        let mut buf = [0u8; 8];
        loop {
            let n = unsafe { libc::read(fd, buf.as_mut_ptr().cast(), 8) };
            if n < 0 && std::io::Error::last_os_error().raw_os_error() == Some(libc::EINTR) {
                continue;
            }
            glib::MainContext::default().invoke(look);
            if n < 0 {
                // The clock was set: until the main loop has set the timer again, it says so over and over.
                std::thread::sleep(Duration::from_millis(200));
            }
        }
    });
}

fn arm(at: Option<i64>) {
    let mut spec: libc::itimerspec = unsafe { std::mem::zeroed() };
    // (Nothing due: a day far away, so that it is still noticed when the clock is set.)
    spec.it_value.tv_sec = at.unwrap_or(now() + 400 * 86_400).max(1) as _;
    unsafe { libc::timerfd_settime(TIMER.get(), libc::TFD_TIMER_ABSTIME | libc::TFD_TIMER_CANCEL_ON_SET, &spec, std::ptr::null_mut()) };
}

/// SIGTERM, which is how the login ends this: everything is put back first. The handler only writes to a pipe.
fn on_term(main: &glib::MainLoop) {
    static FD: AtomicI32 = AtomicI32::new(-1);
    extern "C" fn told(_: libc::c_int) {
        unsafe { libc::write(FD.load(Ordering::Relaxed), b"q".as_ptr().cast(), 1) };
    }
    let mut p = [0; 2];
    if unsafe { libc::pipe2(p.as_mut_ptr(), libc::O_CLOEXEC) } != 0 {
        return;
    }
    FD.store(p[1], Ordering::Relaxed);
    for s in [libc::SIGTERM, libc::SIGINT] {
        unsafe { libc::signal(s, told as *const () as libc::sighandler_t) };
    }
    let main = main.clone();
    let _ = std::thread::Builder::new().name("term".into()).spawn(move || {
        let mut b = [0u8; 1];
        while unsafe { libc::read(p[0], b.as_mut_ptr().cast(), 1) } < 0 {}
        main.quit();
    });
}

fn main() {
    let context = glib::MainContext::default();
    let _mine = context.acquire();
    if !folder().join("due").is_dir() {
        // No login screen by greetd, or no wake helper.
        return;
    }
    let _ = gst::init();
    // It may have been cut off while it rang.
    motor::rest();
    loud::put_back();
    let main = glib::MainLoop::new(None, false);
    on_term(&main);
    wall_clock();
    let changed = gio::File::for_path(folder().join("due")).monitor_directory(gio::FileMonitorFlags::WATCH_MOVES, gio::Cancellable::NONE);
    if let Ok(m) = &changed {
        m.connect_changed(|_, _, _, _| {
            read_people();
            look();
        });
    }
    system::on_resume(look);
    read_people();
    look();
    main.run();
    let loud = RINGS.with(|r| r.borrow_mut().as_mut().and_then(|r| r.loud.take()));
    quiet();
    if let Some(l) = loud {
        l.end();
    }
}
