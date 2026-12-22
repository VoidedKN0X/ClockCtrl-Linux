// SPDX-License-Identifier: GPL-3.0-only
//! Alarms, timers, the stopwatch and the world clock (ClockStore.kt's data classes).

use serde::{Deserialize, Serialize};

use crate::data::tz;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Alarm {
    pub id: i32,
    pub hour: i32,
    pub minute: i32,
    /// ISO days (1 = Monday … 7 = Sunday). Empty: rings once.
    pub days: Vec<i32>,
    pub enabled: bool,
    pub label: String,
    /// The sound file; None is the default alarm sound, "" is silent.
    pub ringtone: Option<String>,
    pub vibrate: bool,
    /// A one-time alarm on a fixed date (yyyy-mm-dd), or None for the next time it comes round.
    pub date: Option<String>,
    /// Skip the next ring of a repeating alarm, until this moment (epoch ms).
    pub skip_until: i64,
    /// Sunrise: the screen brightens for this many minutes before the alarm rings (0: off).
    pub sunrise_minutes: i32,
    /// Dismiss only after solving a sum: 0 off, 1 easy, 2 medium, 3 hard. Snooze is never guarded.
    pub challenge: i32,
}

impl Default for Alarm {
    fn default() -> Self {
        Alarm { id: -1, hour: 7, minute: 0, days: vec![], enabled: true, label: String::new(), ringtone: None, vibrate: true, date: None, skip_until: 0, sunrise_minutes: 0, challenge: 0 }
    }
}

pub fn parse_date(s: &str) -> Option<(i32, i32, i32)> {
    let mut it = s.split('-');
    let (y, m, d) = (it.next()?.parse().ok()?, it.next()?.parse().ok()?, it.next()?.parse().ok()?);
    if it.next().is_some() || !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    gtk::glib::DateTime::from_utc(y, m, d, 0, 0, 0.0).ok()?;
    Some((y, m, d))
}

impl Alarm {
    pub fn repeating(&self) -> bool {
        !self.days.is_empty()
    }

    pub fn same_days(&self, other: &[i32]) -> bool {
        let mut a = self.days.clone();
        let mut b = other.to_vec();
        a.sort();
        a.dedup();
        b.sort();
        b.dedup();
        a == b
    }

    /// The next time this alarm rings after [from] (epoch ms), or None when it never will (a past
    /// one-time date).
    pub fn next(&self, from: i64) -> Option<i64> {
        let z = tz::local();
        if let (Some((y, m, d)), false) = (self.date.as_deref().and_then(parse_date), self.repeating()) {
            let t = tz::make(&z, y, m, d, self.hour, self.minute)?;
            return (t > from).then_some(t);
        }
        let after = self.skip_until.max(from);
        let start = tz::at(after, &z);
        let noon = gtk::glib::DateTime::new(&z, start.year(), start.month(), start.day_of_month(), 12, 0, 0.0).ok()?;
        for i in 0..8 {
            let day = noon.add_days(i).ok()?;
            let t = tz::make(&z, day.year(), day.month(), day.day_of_month(), self.hour, self.minute)?;
            if t > after && (!self.repeating() || self.days.contains(&day.day_of_week())) {
                return Some(t);
            }
        }
        None
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct Timer {
    pub id: i32,
    pub label: String,
    /// How long it was set for.
    pub length_ms: i64,
    /// Left when paused (or the full length when reset).
    pub remaining_ms: i64,
    /// When it ends (epoch ms) while running; 0 when not running.
    pub end_at: i64,
    pub ringing: bool,
}

impl Timer {
    pub fn running(&self) -> bool {
        self.end_at > 0 && !self.ringing
    }
    pub fn left(&self, now: i64) -> i64 {
        if self.running() { (self.end_at - now).max(0) } else { self.remaining_ms }
    }
    pub fn is_reset(&self) -> bool {
        !self.running() && !self.ringing && self.remaining_ms == self.length_ms
    }
    /// After Stop on a finished timer: no longer ringing, back to its starting length.
    pub fn stopped_after_ringing(&self) -> Timer {
        if self.ringing { Timer { ringing: false, remaining_ms: self.length_ms, end_at: 0, ..self.clone() } } else { self.clone() }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct Stopwatch {
    /// Wall-clock start of the current run (epoch ms), 0 while stopped.
    pub running_since: i64,
    /// Time counted before the current run.
    pub accumulated_ms: i64,
    /// Lap split times (total time at each lap).
    pub laps: Vec<i64>,
}

impl Stopwatch {
    pub fn running(&self) -> bool {
        self.running_since > 0
    }
    pub fn elapsed(&self, now: i64) -> i64 {
        self.accumulated_ms + if self.running() { (now - self.running_since).max(0) } else { 0 }
    }
}

/// A snoozed alarm that rings again at [until].
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct Snooze {
    pub id: i32,
    pub until: i64,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct ClockData {
    pub alarms: Vec<Alarm>,
    pub timers: Vec<Timer>,
    pub stopwatch: Stopwatch,
    /// World clock: time zone ids.
    pub cities: Vec<String>,
    pub next_id: i32,
    pub snooze_minutes: i32,
    /// An alarm nobody stops goes quiet after this long (and shows as missed).
    pub ring_minutes: i32,
    /// The alarm sound grows from quiet to full over this many seconds (0: full right away).
    pub gradual_seconds: i32,
    /// Sound for finished timers: None is the default alarm sound, "" is silent.
    pub timer_ringtone: Option<String>,
    pub timer_vibrate: bool,
    /// The speaker volume while an alarm or timer rings, in percent (0: leave the phone's volume).
    pub alarm_volume: i32,
    /// Snoozed alarms (Android keeps these as pending alarms).
    pub snoozed: Vec<Snooze>,
    /// The quiet "upcoming alarm" notice shows this many minutes before an alarm rings (0: off).
    pub upcoming_minutes: i32,
}

impl Default for ClockData {
    fn default() -> Self {
        ClockData {
            alarms: vec![],
            timers: vec![],
            stopwatch: Stopwatch::default(),
            cities: vec![],
            next_id: 1,
            snooze_minutes: 10,
            ring_minutes: 10,
            gradual_seconds: 30,
            timer_ringtone: None,
            timer_vibrate: true,
            alarm_volume: 80,
            snoozed: vec![],
            upcoming_minutes: 120,
        }
    }
}

impl ClockData {
    /// The next alarm that will ring (a snooze counts), for the clock and alarms screens.
    pub fn next_alarm(&self, now: i64) -> Option<(Alarm, i64)> {
        let mut best: Option<(Alarm, i64)> = None;
        for a in self.alarms.iter().filter(|a| a.enabled) {
            if let Some(t) = a.next(now) {
                if best.as_ref().is_none_or(|(_, b)| t < *b) {
                    best = Some((a.clone(), t));
                }
            }
        }
        for s in &self.snoozed {
            if s.until > now {
                if let Some(a) = self.alarms.iter().find(|a| a.id == s.id) {
                    if best.as_ref().is_none_or(|(_, b)| s.until < *b) {
                        best = Some((a.clone(), s.until));
                    }
                }
            }
        }
        best
    }

    pub fn alarm(&self, id: i32) -> Option<&Alarm> {
        self.alarms.iter().find(|a| a.id == id)
    }
    pub fn timer(&self, id: i32) -> Option<&Timer> {
        self.timers.iter().find(|t| t.id == id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(y: i32, m: i32, d: i32, h: i32, min: i32) -> i64 {
        tz::make(&tz::local(), y, m, d, h, min).unwrap()
    }

    #[test]
    fn next_ring() {
        unsafe { std::env::set_var("TZ", "Europe/Brussels") };
        // 2026-12-14 is a Monday.
        let now = ms(2026, 12, 14, 8, 0);
        let once = Alarm { hour: 7, minute: 30, ..Default::default() };
        assert_eq!(once.next(now), Some(ms(2026, 12, 15, 7, 30)));
        let later = Alarm { hour: 9, minute: 0, ..Default::default() };
        assert_eq!(later.next(now), Some(ms(2026, 12, 14, 9, 0)));
        let weekend = Alarm { hour: 7, minute: 0, days: vec![6, 7], ..Default::default() };
        assert_eq!(weekend.next(now), Some(ms(2026, 12, 19, 7, 0)));
        let skipped = Alarm { skip_until: ms(2026, 12, 19, 7, 1), ..weekend.clone() };
        assert_eq!(skipped.next(now), Some(ms(2026, 12, 20, 7, 0)));
        let past = Alarm { date: Some("2026-12-01".into()), ..once.clone() };
        assert_eq!(past.next(now), None);
        // Spring forward: 02:30 doesn't exist on 2027-03-28 in Brussels; it rings at 03:00.
        let gap = Alarm { hour: 2, minute: 30, date: Some("2027-03-28".into()), ..Default::default() };
        assert_eq!(gap.next(now), Some(ms(2027, 3, 28, 3, 0)));
    }
}
