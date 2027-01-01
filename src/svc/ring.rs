// SPDX-License-Identifier: GPL-3.0-only
//! Rings an alarm or a finished timer (RingService.kt): the sound at alarm volume (growing
//! louder if you chose that), vibration through feedbackd, an urgent notification that turns the
//! screen on, and the ringing window. While something rings the phone can't sleep (a logind
//! inhibitor, Android's wake lock). Ringing is never behind the app lock.

use std::cell::{Cell, RefCell};

use gtk::glib;
use gtk::prelude::*;

use crate::data::paths::now_ms;
use crate::data::store;
use crate::events::{self, Event};
use crate::svc::{notify, ops, sound, system};

/// What's ringing right now, for the ringing window.
#[derive(Clone, Debug, PartialEq)]
pub struct Ringing {
    pub is_timer: bool,
    pub id: i32,
    pub label: String,
    pub started_at: i64,
    /// Dismiss sum level (0: none). Snooze is never guarded.
    pub challenge: i32,
}

/// After a sunrise the sound always fades in, even with "Gradually louder" off.
const SUNRISE_FADE_SECONDS: i32 = 30;

thread_local! {
    static RINGING: RefCell<Option<Ringing>> = const { RefCell::new(None) };
    static AWAKE: RefCell<Option<system::Inhibitor>> = const { RefCell::new(None) };
    static SESSION_COOKIE: Cell<u32> = const { Cell::new(0) };
    static LIMIT: RefCell<Option<glib::SourceId>> = const { RefCell::new(None) };
}

pub fn current() -> Option<Ringing> {
    RINGING.with(|r| r.borrow().clone())
}

/// The alarm [id] is due.
pub fn ring_alarm(id: i32) {
    ring_alarm_since(id, now_ms());
}

/// The alarm [id] was due at [since] (ms) and still rings: for what is left of its time.
pub fn ring_alarm_since(id: i32, since: i64) {
    let late = (now_ms() - since).max(0) / 1000;
    let Some(alarm) = store::get().alarm(id).cloned() else { return };
    // Set the next ring straight away, so a repeating alarm keeps working even if this one isn't stopped.
    ops::after_ring(id);
    crate::svc::sunrise::stop(id);
    if let Some(cur) = current().filter(|c| !c.is_timer) {
        notify::missed(&cur.label);
    }
    let d = store::get();
    let gradual = if alarm.sunrise_minutes > 0 { d.gradual_seconds.max(SUNRISE_FADE_SECONDS) } else { d.gradual_seconds };
    ring(Ringing { is_timer: false, id, label: alarm.label.clone(), started_at: now_ms(), challenge: alarm.challenge }, alarm.ringtone.as_deref(), alarm.vibrate, gradual, late as u32);
}

/// The timer [id] has finished.
pub fn ring_timer(id: i32) {
    let Some(timer) = store::get().timer(id).cloned() else { return };
    ops::set_timer_ringing(id);
    let d = store::get();
    ring(Ringing { is_timer: true, id, label: timer.label.clone(), started_at: now_ms(), challenge: 0 }, d.timer_ringtone.as_deref(), d.timer_vibrate, 0, 0);
}

fn ring(r: Ringing, ringtone: Option<&str>, vibrate: bool, gradual: i32, late: u32) {
    sound::stop();
    system::stop_vibration();
    let replaced = RINGING.with(|x| x.replace(Some(r.clone())));
    // A timer that was ringing and is now taken over is finished like Stop does.
    if let Some(old) = replaced.filter(|o| o.is_timer && !(r.is_timer && r.id == o.id)) {
        ops::clear_ringing(old.id);
    }
    // Awake for as long as this rings: the phone can't sleep and the screen stays on.
    AWAKE.with(|a| {
        if a.borrow().is_none() {
            a.replace(system::inhibit(true, "An alarm or timer is ringing"));
        }
    });
    if SESSION_COOKIE.with(|c| c.get()) == 0 {
        if let Some(app) = crate::app::get() {
            let c = app.inhibit(None::<&gtk::Window>, gtk::ApplicationInhibitFlags::SUSPEND | gtk::ApplicationInhibitFlags::IDLE, Some("An alarm or timer is ringing"));
            SESSION_COOKIE.with(|x| x.set(c));
        }
    }
    notify::ringing(&r);
    let d = store::get();
    let ring_s = d.ring_minutes.clamp(1, 60) as u32 * 60;
    let ring_s = ring_s.saturating_sub(late).max(1);
    // The window with its buttons and the vibration first: they don't depend on the sound.
    crate::ui::ringing::present();
    if vibrate {
        system::start_vibration(ring_s as i32);
    }
    let ready = if ringtone != Some("") { system::raise_volume(d.alarm_volume) } else { None };
    sound::play(ringtone, gradual, ready, move || {
        // No sound (the phone's sound service doesn't answer): it vibrates, also when that is off.
        if !vibrate {
            system::start_vibration(ring_s as i32);
        }
    });
    let started = r.started_at;
    let id = glib::timeout_add_seconds_local_once(ring_s, move || {
        LIMIT.with(|l| l.replace(None));
        if let Some(now) = current().filter(|n| n.started_at == started) {
            if !now.is_timer {
                notify::missed(&now.label);
            }
            stop_ringing();
        }
    });
    if let Some(old) = LIMIT.with(|l| l.replace(Some(id))) {
        sound::remove_source(old);
    }
    events::emit(Event::Ringing);
}

/// Snooze (an alarm): rings again after the snooze length.
pub fn snooze() {
    let Some(r) = current() else { return };
    if !r.is_timer {
        let minutes = store::get().snooze_minutes.max(1) as i64;
        let until = now_ms() + minutes * 60_000;
        ops::snooze_alarm(r.id, until);
        notify::snoozed(r.id, &r.label, until, r.challenge);
    }
    stop_ringing();
}

pub fn dismiss() {
    if current().is_some_and(|r| !r.is_timer) {
        stop_ringing();
    }
}

/// Stop for a timer: the one ringing ([id] None: whichever), or one that isn't ringing any more.
pub fn stop_timer(id: Option<i32>) {
    match current() {
        Some(r) if r.is_timer && id.is_none_or(|i| i == r.id) => stop_ringing(),
        _ => {
            if let Some(i) = id {
                ops::clear_ringing(i);
            }
        }
    }
}

fn stop_ringing() {
    let r = RINGING.with(|x| x.borrow_mut().take());
    sound::stop();
    system::stop_vibration();
    system::restore_volume();
    if let Some(l) = LIMIT.with(|l| l.borrow_mut().take()) {
        sound::remove_source(l);
    }
    notify::withdraw("ring");
    if let Some(r) = &r {
        if r.is_timer {
            // A finished timer that was stopped goes back to its starting length.
            ops::clear_ringing(r.id);
        }
    }
    AWAKE.with(|a| a.replace(None));
    let c = SESSION_COOKIE.with(|c| c.replace(0));
    if c != 0 {
        if let Some(app) = crate::app::get() {
            app.uninhibit(c);
        }
    }
    events::emit(Event::Ringing);
}
