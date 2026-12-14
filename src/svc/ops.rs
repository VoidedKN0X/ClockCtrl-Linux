// SPDX-License-Identifier: GPL-3.0-only
//! Alarm, timer and stopwatch actions (Scheduler.kt, Receivers.kt: Alarms, Timers, Watch), used
//! by the app, the notification buttons and other apps alike. Every change goes through the
//! store; the scheduler follows it and sets the next wake-up.

use crate::data::model::{Alarm, Snooze, Stopwatch, Timer};
use crate::data::paths::now_ms;
use crate::data::store;
use crate::svc::{notify, ring};

// ---------- Alarms ----------

/// Saves the alarm (sorted by time). A changed alarm replaces any pending snooze.
pub fn save_alarm(a: Alarm) {
    store::update(|d| {
        if let Some(x) = d.alarms.iter_mut().find(|x| x.id == a.id) {
            *x = a.clone();
        } else {
            d.alarms.push(a.clone());
        }
        d.alarms.sort_by_key(|x| (x.hour, x.minute));
        d.snoozed.retain(|s| s.id != a.id);
    });
    notify::cancel_snoozed(a.id);
}

pub fn delete_alarm(id: i32) {
    store::update(|d| {
        d.alarms.retain(|a| a.id != id);
        d.snoozed.retain(|s| s.id != id);
    });
    notify::cancel_snoozed(id);
    crate::svc::sunrise::stop(id);
}

/// After an alarm rang: a one-time alarm switches off, a repeating one is set for its next day.
pub fn after_ring(id: i32) {
    let Some(a) = store::get().alarm(id).cloned() else { return };
    let updated = if a.repeating() { Alarm { skip_until: 0, ..a } } else { Alarm { enabled: false, date: None, ..a } };
    store::update(|d| {
        if let Some(x) = d.alarms.iter_mut().find(|x| x.id == id) {
            *x = updated;
        }
    });
}

/// Skip the next ring (a one-time alarm switches off).
pub fn skip_next(id: i32) {
    let Some(a) = store::get().alarm(id).cloned() else { return };
    if !a.repeating() {
        save_alarm(Alarm { enabled: false, date: None, ..a });
        return;
    }
    let Some(next) = a.next(now_ms()) else { return };
    save_alarm(Alarm { skip_until: next + 60_000, ..a });
}

pub fn snooze_alarm(id: i32, until: i64) {
    store::update(|d| {
        d.snoozed.retain(|s| s.id != id);
        d.snoozed.push(Snooze { id, until });
    });
}

/// "Dismiss" on a snoozed-alarm notification.
pub fn cancel_snooze(id: i32) {
    store::update(|d| d.snoozed.retain(|s| s.id != id));
    notify::cancel_snoozed(id);
}

// ---------- Timers ----------

pub fn add_timer(length_ms: i64, label: &str, start: bool) -> i32 {
    let id = store::new_id();
    let now = now_ms();
    let t = Timer { id, label: label.chars().take(60).collect(), length_ms, remaining_ms: length_ms, end_at: if start { now + length_ms } else { 0 }, ringing: false };
    store::update(|d| d.timers.push(t));
    id
}

fn change(id: i32, f: impl FnOnce(&mut Timer)) {
    store::update(|d| {
        if let Some(t) = d.timers.iter_mut().find(|t| t.id == id) {
            f(t);
        }
    });
}

pub fn pause_timer(id: i32) {
    let now = now_ms();
    change(id, |t| {
        if t.running() {
            t.remaining_ms = t.left(now);
            t.end_at = 0;
        }
    });
}

pub fn resume_timer(id: i32) {
    let now = now_ms();
    change(id, |t| {
        if !t.running() && t.remaining_ms > 0 && !t.ringing {
            t.end_at = now + t.remaining_ms;
        }
    });
}

pub fn add_minute(id: i32) {
    let Some(t) = store::get().timer(id).cloned() else { return };
    let now = now_ms();
    if t.ringing {
        // +1 minute on a ringing timer: stop the sound and run one more minute.
        change(id, |t| {
            t.ringing = false;
            t.remaining_ms = 60_000;
            t.end_at = now + 60_000;
        });
        ring::stop_timer(Some(id));
    } else {
        change(id, |x| {
            if x.running() {
                x.end_at += 60_000;
            } else {
                x.remaining_ms += 60_000;
            }
            x.length_ms += 60_000;
        });
    }
}

pub fn reset_timer(id: i32) {
    let was_ringing = store::get().timer(id).is_some_and(|t| t.ringing);
    change(id, |t| {
        t.remaining_ms = t.length_ms;
        t.end_at = 0;
        t.ringing = false;
    });
    if was_ringing {
        ring::stop_timer(Some(id));
    }
}

pub fn delete_timer(id: i32) {
    let was_ringing = store::get().timer(id).is_some_and(|t| t.ringing);
    store::update(|d| d.timers.retain(|t| t.id != id));
    if was_ringing {
        ring::stop_timer(Some(id));
    }
}

pub fn rename_timer(id: i32, label: &str) {
    let l: String = label.chars().take(60).collect();
    change(id, |t| t.label = l);
}

pub fn set_timer_ringing(id: i32) {
    change(id, |t| {
        t.ringing = true;
        t.remaining_ms = 0;
        t.end_at = 0;
    });
}

/// A finished timer that no longer rings goes back to its starting length (what Stop does).
/// Only for a timer still marked as ringing, so one given +1 minute keeps running.
pub fn clear_ringing(id: i32) {
    if !store::get().timer(id).is_some_and(|t| t.ringing) {
        return;
    }
    change(id, |t| *t = t.stopped_after_ringing());
}

// ---------- Stopwatch ----------

fn watch(from_app: bool, f: impl FnOnce(&mut Stopwatch)) {
    if from_app {
        store::update_deferred(|d| f(&mut d.stopwatch));
    } else {
        store::update(|d| f(&mut d.stopwatch));
    }
}

pub fn watch_start(from_app: bool) {
    let now = now_ms();
    watch(from_app, |s| {
        if !s.running() {
            s.running_since = now;
        }
    });
}

pub fn watch_pause(from_app: bool) {
    let now = now_ms();
    watch(from_app, |s| {
        if s.running() {
            *s = Stopwatch { running_since: 0, accumulated_ms: s.elapsed(now), laps: std::mem::take(&mut s.laps) };
        }
    });
}

pub fn watch_lap(from_app: bool) {
    let now = now_ms();
    watch(from_app, |s| {
        if s.running() && s.laps.len() < 999 {
            let e = s.elapsed(now);
            s.laps.push(e);
        }
    });
}

pub fn watch_reset(from_app: bool) {
    watch(from_app, |s| *s = Stopwatch::default());
}
