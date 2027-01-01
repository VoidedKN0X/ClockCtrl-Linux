// SPDX-License-Identifier: GPL-3.0-only
//! ClockCtrl's notifications (Notifications.kt), through Phosh's notification centre. Everything
//! is local; nothing is sent anywhere. A ringing alarm or timer is an urgent (critical)
//! notification, which also turns the screen on over the lock screen.

use std::cell::RefCell;
use std::collections::HashMap;

use gtk::gio;
use gtk::prelude::*;

use crate::data::model::{Alarm, ClockData, Stopwatch};
use crate::data::tz::{format_ms, time_text};
use crate::i18n::{f, t};
use crate::svc::ring::Ringing;

thread_local! {
    /// What each notification shows now, so unchanged ones aren't sent again.
    static SHOWN: RefCell<HashMap<String, String>> = RefCell::new(HashMap::new());
}

fn app() -> Option<adw::Application> {
    crate::app::get()
}

/// Sends [n] as [id] unless the same [key] is already showing.
fn send(id: &str, key: String, n: &gio::Notification) {
    let Some(a) = app() else { return };
    let same = SHOWN.with(|s| s.borrow().get(id) == Some(&key));
    if same {
        return;
    }
    a.send_notification(Some(id), n);
    SHOWN.with(|s| s.borrow_mut().insert(id.to_string(), key));
}

pub fn withdraw(id: &str) {
    let was = SHOWN.with(|s| s.borrow_mut().remove(id).is_some());
    if let (true, Some(a)) = (was, app()) {
        a.withdraw_notification(id);
    }
}

fn new(title: &str, body: Option<&str>, icon: &str, open_tab: &str) -> gio::Notification {
    let n = gio::Notification::new(title);
    if let Some(b) = body.filter(|b| !b.is_empty()) {
        n.set_body(Some(b));
    }
    n.set_icon(&gio::ThemedIcon::new(icon));
    n.set_default_action_and_target_value("app.show-tab", Some(&open_tab.to_variant()));
    n
}

/// The ringing alarm or timer: urgent, with Snooze and Dismiss (or Stop and +1 min).
pub fn ringing(r: &Ringing) {
    let title = if r.label.is_empty() { if r.is_timer { t("Time's up") } else { t("Alarm") }.to_string() } else { r.label.clone() };
    let body = if r.is_timer { t("Time's up").to_string() } else { time_text(r.started_at) };
    let n = new(&title, Some(&body), "alarm-symbolic", if r.is_timer { "timer" } else { "alarms" });
    n.set_priority(gio::NotificationPriority::Urgent);
    n.set_category(Some("x-gnome.alarm"));
    n.set_default_action("app.show-ringing");
    if r.is_timer {
        n.add_button_with_target_value(t("Stop"), "app.timer-stop", Some(&r.id.to_variant()));
        n.add_button_with_target_value(t("+1 min"), "app.timer-add-minute", Some(&r.id.to_variant()));
    } else {
        n.add_button(t("Snooze"), "app.snooze");
        // With a dismiss sum, dismissing happens on the alarm screen only.
        if r.challenge <= 0 {
            n.add_button(t("Dismiss"), "app.dismiss");
        }
    }
    // Always sent again: a new ring has to wake the screen.
    SHOWN.with(|s| s.borrow_mut().remove("ring"));
    send("ring", format!("{}:{}", r.id, r.started_at), &n);
}

/// A sunrise is starting. [take_over]: urgent (the screen turns on); else a quiet note because
/// the phone is in use.
pub fn sunrise(a: &Alarm, ring_at: i64, take_over: bool) {
    let title = if a.label.is_empty() { t("Sunrise alarm").to_string() } else { a.label.clone() };
    let n = new(&title, Some(&f("Alarm at {time}", &[("time", &time_text(ring_at))])), "daytime-sunrise-symbolic", "alarms");
    n.set_priority(if take_over { gio::NotificationPriority::Urgent } else { gio::NotificationPriority::Low });
    n.set_default_action_and_target_value("app.show-sunrise", Some(&a.id.to_variant()));
    // Skipping from here would get round the dismiss sum; with one, skip on the sunrise page.
    if a.challenge <= 0 {
        n.add_button_with_target_value(t("Skip this alarm"), "app.alarm-skip", Some(&(a.id, ring_at).to_variant()));
    }
    send(&format!("sunrise-{}", a.id), format!("{ring_at}:{take_over}"), &n);
}

/// The quiet notice some time before an alarm rings, with a button to skip that ring.
pub fn upcoming(a: &Alarm, ring_at: i64) {
    let title = if a.label.is_empty() { t("Upcoming alarm").to_string() } else { a.label.clone() };
    let n = new(&title, Some(&f("Rings at {time}", &[("time", &time_text(ring_at))])), "alarm-symbolic", "alarms");
    n.set_priority(gio::NotificationPriority::Low);
    // Skipping from here would get round the dismiss sum.
    if a.challenge <= 0 {
        n.add_button_with_target_value(t("Skip this alarm"), "app.alarm-skip", Some(&(a.id, ring_at).to_variant()));
    }
    send(&format!("upcoming-{}", a.id), format!("{ring_at}"), &n);
}

pub fn cancel_upcoming(id: i32) {
    withdraw(&format!("upcoming-{id}"));
}

pub fn cancel_sunrise(id: i32) {
    withdraw(&format!("sunrise-{id}"));
}

/// One notification per running or paused timer.
pub fn update_timers(d: &ClockData) {
    for tm in &d.timers {
        let id = format!("timer-{}", tm.id);
        if tm.ringing || tm.is_reset() {
            withdraw(&id);
            continue;
        }
        let title = if tm.label.is_empty() { t("Timer").to_string() } else { tm.label.clone() };
        let (body, key) = if tm.running() {
            (f("Ends at {time}", &[("time", &time_text(tm.end_at))]), format!("run:{}:{}", tm.end_at, title))
        } else {
            (f("Paused · {left} left", &[("left", &format_ms(tm.remaining_ms, false))]), format!("pause:{}:{}", tm.remaining_ms, title))
        };
        let n = new(&title, Some(&body), "org.gnome.Settings-time-symbolic", "timer");
        n.set_priority(gio::NotificationPriority::Low);
        if tm.running() {
            n.add_button_with_target_value(t("Pause"), "app.timer-pause", Some(&tm.id.to_variant()));
            n.add_button_with_target_value(t("+1 min"), "app.timer-add-minute", Some(&tm.id.to_variant()));
        } else {
            n.add_button_with_target_value(t("Resume"), "app.timer-resume", Some(&tm.id.to_variant()));
            n.add_button_with_target_value(t("Reset"), "app.timer-reset", Some(&tm.id.to_variant()));
        }
        send(&id, key, &n);
    }
    // Timers that were deleted.
    let gone: Vec<String> = SHOWN.with(|s| s.borrow().keys().filter(|k| k.starts_with("timer-") && !d.timers.iter().any(|tm| format!("timer-{}", tm.id) == **k)).cloned().collect());
    for g in gone {
        withdraw(&g);
    }
}

pub fn update_stopwatch(sw: &Stopwatch) {
    if !sw.running() && sw.accumulated_ms == 0 {
        withdraw("stopwatch");
        return;
    }
    let (body, key) = if sw.running() {
        let b = if sw.laps.is_empty() { f("Started at {time}", &[("time", &time_text(sw.running_since - sw.accumulated_ms))]) } else { f("Lap {n}", &[("n", &(sw.laps.len() + 1))]) };
        (b.clone(), format!("run:{b}"))
    } else {
        let b = f("Paused at {time}", &[("time", &format_ms(sw.accumulated_ms, true))]);
        (b.clone(), format!("pause:{b}"))
    };
    let n = new(t("Stopwatch"), Some(&body), "org.gnome.Settings-time-symbolic", "stopwatch");
    n.set_priority(gio::NotificationPriority::Low);
    if sw.running() {
        n.add_button(t("Pause"), "app.watch-pause");
        n.add_button(t("Lap"), "app.watch-lap");
    } else {
        n.add_button(t("Resume"), "app.watch-resume");
        n.add_button(t("Reset"), "app.watch-reset");
    }
    send("stopwatch", key, &n);
}

pub fn snoozed(id: i32, label: &str, until: i64, challenge: i32) {
    let title = if label.is_empty() { t("Alarm").to_string() } else { label.to_string() };
    let n = new(&title, Some(&f("Snoozed until {time}", &[("time", &time_text(until))])), "alarm-symbolic", "alarms");
    n.set_priority(gio::NotificationPriority::Low);
    // An alarm with a dismiss sum is dismissed by solving it when it rings again, not from here.
    if challenge <= 0 {
        n.add_button_with_target_value(t("Dismiss"), "app.cancel-snooze", Some(&id.to_variant()));
    }
    send(&format!("snooze-{id}"), format!("{until}"), &n);
}

pub fn cancel_snoozed(id: i32) {
    withdraw(&format!("snooze-{id}"));
}

pub fn missed(label: &str) {
    let now = crate::data::paths::now_ms();
    let body = [label.to_string(), time_text(now)].into_iter().filter(|s| !s.trim().is_empty()).collect::<Vec<_>>().join(" · ");
    let n = new(t("Missed alarm"), Some(&body), "alarm-symbolic", "alarms");
    n.set_priority(gio::NotificationPriority::Normal);
    SHOWN.with(|s| s.borrow_mut().remove("missed"));
    send("missed", body, &n);
}

/// What was due while ClockCtrl wasn't running: (time, name), the oldest first. `timers`: only timers are among them.
pub fn missed_meanwhile(what: &[(i64, String)], timers: bool) {
    let day = |ms: i64| crate::data::tz::local_at(ms).ymd();
    let today = day(crate::data::paths::now_ms());
    let body = what
        .iter()
        .rev()
        .take(5)
        .map(|(at, label)| {
            let d = crate::data::tz::local_at(*at);
            let date = if day(*at) == today { String::new() } else { format!("{} ", crate::data::tz::day_short(d.day_of_week())) };
            [label.trim().to_string(), format!("{date}{}", time_text(*at))].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ")
        })
        .collect::<Vec<_>>()
        .join("\n");
    let n = new(if timers { t("Missed timer") } else { t("Missed alarm") }, Some(&body), "alarm-symbolic", "alarms");
    n.set_priority(gio::NotificationPriority::Normal);
    SHOWN.with(|s| s.borrow_mut().remove("missed"));
    send("missed", body, &n);
}

/// Every notification ClockCtrl shows goes (when it quits).
pub fn withdraw_all() {
    let ids: Vec<String> = SHOWN.with(|s| s.borrow().keys().cloned().collect());
    for id in ids {
        withdraw(&id);
    }
}
