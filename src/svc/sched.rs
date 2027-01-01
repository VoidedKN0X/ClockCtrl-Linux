// SPDX-License-Identifier: GPL-3.0-only
//! The scheduler (Scheduler.kt, BootReceiver): every alarm, snooze, sunrise and timer on one
//! wall-clock timer (timerfd on CLOCK_REALTIME), which also fires right after the phone wakes
//! from suspend and notices when the clock is set. Set again after every change, a change of
//! time zone and every wake-up. The earliest of them is handed to the wake helper so the phone
//! wakes from suspend in time.

use std::cell::{Cell, RefCell};

use gtk::{gio, glib};
use gtk::prelude::*;

use crate::data::model::ClockData;
use crate::data::paths::now_ms;
use crate::data::{settings, store, sunrise};
use crate::events::{self, Event};
use crate::svc::{login, notify, ops, ring, system, upcoming, wake};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Due {
    Alarm(i32),
    Snooze(i32),
    Sunrise(i32),
    Timer(i32),
    /// The moment an alarm's "upcoming alarm" notice is due: nothing rings, the phone isn't woken.
    Upcoming(i32),
}

#[derive(Clone, Copy, Debug)]
struct Ev {
    at: i64,
    due: Due,
}

thread_local! {
    static FD: Cell<i32> = const { Cell::new(-1) };
    static ARMED: RefCell<Vec<Ev>> = const { RefCell::new(vec![]) };
    static BRIDGE: RefCell<Option<system::Inhibitor>> = const { RefCell::new(None) };
    static TZ_MONITOR: RefCell<Option<gio::FileMonitor>> = const { RefCell::new(None) };
}

/// Starts the scheduler (once, in the primary instance).
pub fn init() {
    let fd = unsafe { libc::timerfd_create(libc::CLOCK_REALTIME, libc::TFD_CLOEXEC) };
    if fd >= 0 {
        FD.with(|f| f.set(fd));
        // A thread waits on the timer and wakes the main loop.
        let (tx, rx) = async_channel::unbounded::<()>();
        std::thread::Builder::new()
            .name("clockctrl-timer".into())
            .spawn(move || {
                let mut buf = [0u8; 8];
                loop {
                    // ECANCELED: the clock was set. Either way everything is worked out again.
                    let n = unsafe { libc::read(fd, buf.as_mut_ptr() as *mut libc::c_void, 8) };
                    if n < 0 && std::io::Error::last_os_error().raw_os_error() == Some(libc::EINTR) {
                        continue;
                    }
                    if tx.send_blocking(()).is_err() {
                        break;
                    }
                    if n < 0 {
                        // Disarmed after a clock change until the main loop sets it again.
                        std::thread::sleep(std::time::Duration::from_millis(200));
                    }
                }
            })
            .ok();
        glib::MainContext::default().spawn_local(async move {
            while rx.recv().await.is_ok() {
                reschedule();
            }
        });
    }
    events::on_always(Event::Clock, || {
        reschedule();
        let d = store::get();
        notify::update_timers(&d);
        notify::update_stopwatch(&d.stopwatch);
        crate::svc::sunrise::check();
    });
    // A new time zone moves every alarm.
    if let Ok(m) = gio::File::for_path("/etc").monitor_directory(gio::FileMonitorFlags::WATCH_MOVES, gio::Cancellable::NONE) {
        m.connect_changed(|_, f, other, _| {
            let hit = |x: Option<&gio::File>| x.and_then(|x| x.basename()).is_some_and(|n| n == std::path::Path::new("localtime") || n == std::path::Path::new("timezone"));
            if hit(Some(f)) || hit(other) {
                glib::timeout_add_local_once(std::time::Duration::from_millis(300), || {
                    reschedule();
                    events::emit(Event::Clock);
                });
            }
        });
        TZ_MONITOR.with(|t| t.replace(Some(m)));
    }
    system::on_resume(reschedule);
    // What was due while ClockCtrl wasn't running, before the next times are written over it.
    login::catch_up(now_ms());
    reschedule();
    let d = store::get();
    notify::update_timers(&d);
    notify::update_stopwatch(&d.stopwatch);
}

fn plan(d: &ClockData, now: i64) -> Vec<Ev> {
    let mut out = vec![];
    for a in d.alarms.iter().filter(|a| a.enabled) {
        if let Some(t) = a.next(now) {
            out.push(Ev { at: t, due: Due::Alarm(a.id) });
            if let Some(pre) = sunrise::pre_alarm_at(t, a.sunrise_minutes, now) {
                out.push(Ev { at: pre, due: Due::Sunrise(a.id) });
            }
            // A notice that is due already is shown by upcoming::sync, not by the timer.
            if let Some(n) = upcoming::notice_at(t, d.upcoming_minutes, now).filter(|n| *n > now) {
                out.push(Ev { at: n, due: Due::Upcoming(a.id) });
            }
        }
    }
    for s in &d.snoozed {
        out.push(Ev { at: s.until, due: Due::Snooze(s.id) });
    }
    for t in d.timers.iter().filter(|t| t.running()) {
        out.push(Ev { at: t.end_at, due: Due::Timer(t.id) });
    }
    out.sort_by_key(|e| e.at);
    out
}

fn fire(ev: Ev, now: i64) {
    let d = store::get();
    let late = now - ev.at;
    let limit = d.ring_minutes.clamp(1, 60) as i64 * 60_000;
    match ev.due {
        Due::Alarm(id) | Due::Snooze(id) => {
            if matches!(ev.due, Due::Snooze(_)) {
                store::update(|d| d.snoozed.retain(|s| s.id != id));
                notify::cancel_snoozed(id);
            }
            let Some(a) = d.alarm(id) else { return };
            if late > limit {
                // The phone was off or asleep the whole time it would have rung.
                notify::missed(&a.label);
                ops::after_ring(id);
            } else {
                ring::ring_alarm(id);
            }
        }
        Due::Sunrise(id) => crate::svc::sunrise::begin(id),
        // Shown by upcoming::sync at the end of this round.
        Due::Upcoming(_) => {}
        Due::Timer(id) => {
            if d.timer(id).is_some_and(|t| t.running() && t.end_at <= now + 500) {
                ring::ring_timer(id);
            }
        }
    }
}

/// Works everything out again: rings what's due, sets the timer for the next one.
pub fn reschedule() {
    for _ in 0..4 {
        let now = now_ms();
        let mut due: Vec<Ev> = ARMED.with(|a| a.borrow().iter().filter(|e| e.at <= now + 200).copied().collect());
        // Snoozes and timers that ended while ClockCtrl wasn't running ring now.
        for e in plan(&store::get(), now).into_iter().filter(|e| e.at <= now && matches!(e.due, Due::Timer(_) | Due::Snooze(_))) {
            if !due.iter().any(|x| x.due == e.due) {
                due.push(e);
            }
        }
        ARMED.with(|a| a.borrow_mut().retain(|e| e.at > now + 200));
        if due.is_empty() {
            break;
        }
        due.sort_by_key(|e| e.at);
        for e in due {
            fire(e, now);
        }
    }
    let now = now_ms();
    let d = store::get();
    let p = plan(&d, now);
    upcoming::sync(&d, now);
    // The timer also runs for a notice; the phone is only woken (and kept awake) for what rings.
    arm(p.iter().map(|e| e.at).find(|at| *at > now));
    let next = p.iter().filter(|e| !matches!(e.due, Due::Upcoming(_))).map(|e| e.at).find(|at| *at > now);
    wake::set(next);
    let s = settings::load();
    login::write(&d, now, s.run_in_background && s.ring_before_unlock);
    // The last minute before something is due, and running timers when the phone can't be
    // woken from suspend: no sleeping.
    let soon = next.is_some_and(|n| n - now <= 60_000);
    let timers_need_awake = !wake::helper_installed() && d.timers.iter().any(|t| t.running());
    let want = soon || timers_need_awake;
    BRIDGE.with(|b| {
        let have = b.borrow().is_some();
        if want && !have {
            b.replace(system::inhibit(false, "An alarm or timer is due"));
        } else if !want && have {
            b.replace(None);
        }
    });
    if soon {
        // Let go of the inhibitor again if nothing rings after all.
        glib::timeout_add_local_once(std::time::Duration::from_secs(70), || {
            let now = now_ms();
            let next = ARMED.with(|a| a.borrow().iter().filter(|e| !matches!(e.due, Due::Upcoming(_))).map(|e| e.at).min());
            if next.is_none_or(|n| n - now > 60_000) {
                reschedule();
            }
        });
    }
    ARMED.with(|a| *a.borrow_mut() = p);
}

fn arm(at: Option<i64>) {
    let fd = FD.with(|f| f.get());
    if fd < 0 {
        return;
    }
    let mut spec: libc::itimerspec = unsafe { std::mem::zeroed() };
    if let Some(ms) = at {
        spec.it_value.tv_sec = ms.div_euclid(1000) as _;
        spec.it_value.tv_nsec = (ms.rem_euclid(1000) * 1_000_000) as _;
    }
    let flags = libc::TFD_TIMER_ABSTIME | libc::TFD_TIMER_CANCEL_ON_SET;
    unsafe { libc::timerfd_settime(fd, flags, &spec, std::ptr::null_mut()) };
}
