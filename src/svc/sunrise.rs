// SPDX-License-Identifier: GPL-3.0-only
//! Sunrise alarms (Sunrise.kt): a few minutes before the ring, the screen slowly brightens on a
//! full-screen page. If the phone is being used then (unlocked), a quiet notification shows
//! instead. The ring itself is the normal alarm.

use std::cell::RefCell;
use std::collections::HashMap;

use crate::data::paths::now_ms;
use crate::data::{store, sunrise};
use crate::svc::{notify, ring};

thread_local! {
    /// Sunrises showing now: alarm id → the ring they lead up to.
    static SHOWN: RefCell<HashMap<i32, i64>> = RefCell::new(HashMap::new());
}

/// The pre-alarm fired: start the sunrise if the alarm still rings soon.
pub fn begin(id: i32) {
    let Some(alarm) = store::get().alarm(id).cloned() else { return };
    if !alarm.enabled || alarm.sunrise_minutes <= 0 {
        return;
    }
    let now = now_ms();
    let Some(ring_at) = alarm.next(now) else { return };
    if !sunrise::should_begin(ring_at, alarm.sunrise_minutes, now) {
        return;
    }
    if ring::current().is_some_and(|r| !r.is_timer && r.id == id) {
        return;
    }
    SHOWN.with(|s| s.borrow_mut().insert(id, ring_at));
    let Some(start) = sunrise::start_at(ring_at, alarm.sunrise_minutes) else { return };
    let take_over = crate::svc::system::screen_locked();
    notify::sunrise(&alarm, ring_at, take_over);
    if take_over {
        crate::ui::sunrise::open(id, start, ring_at, true);
    }
}

/// Whether the sunrise for [id] leading to [ring_at] should still show.
pub fn still_due(id: i32, ring_at: i64, now: i64) -> bool {
    let Some(a) = store::get().alarm(id).cloned() else { return false };
    a.enabled && a.sunrise_minutes > 0 && a.next(now) == Some(ring_at) && now < ring_at
}

/// The sunrise for [id], if one is showing: (start, ring).
pub fn showing(id: i32) -> Option<(i64, i64)> {
    let ring_at = SHOWN.with(|s| s.borrow().get(&id).copied())?;
    let a = store::get().alarm(id).cloned()?;
    Some((sunrise::start_at(ring_at, a.sunrise_minutes)?, ring_at))
}

pub fn stop(id: i32) {
    SHOWN.with(|s| s.borrow_mut().remove(&id));
    notify::cancel_sunrise(id);
}

/// After any change: sunrises whose alarm no longer leads to that ring end.
pub fn check() {
    let now = now_ms();
    let shown: Vec<(i32, i64)> = SHOWN.with(|s| s.borrow().iter().map(|(a, b)| (*a, *b)).collect());
    for (id, ring_at) in shown {
        if !still_due(id, ring_at, now) {
            stop(id);
        }
    }
}
