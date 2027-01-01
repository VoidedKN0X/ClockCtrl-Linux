// SPDX-License-Identifier: GPL-3.0-only
//! Alarms before the first login. After a start of the phone nobody's files can be reached until someone logs in, so a
//! small program of the package (clockctrl-login) rings at the login screen. ClockCtrl writes down what is due in the
//! coming days, as numbers only, and after the login it goes on with what happened meanwhile: stopped, snoozed, still
//! ringing or missed. This is also how an alarm is noticed that was due while ClockCtrl wasn't running at all.

#[path = "../login/book.rs"]
#[allow(dead_code)]
mod book;

use std::cell::RefCell;
use std::path::Path;

use book::{Done, State};

use crate::data::model::ClockData;
use crate::data::paths;
use crate::svc::{notify, ops, ring};

const DAY: i64 = 86_400;
const DAYS: i64 = 8;
const LINES: usize = 16;
/// As in ring.rs: after a sunrise the sound always fades in.
const SUNRISE_FADE_SECONDS: i32 = 30;

/// The package's part for the login screen is there.
pub fn installed() -> bool {
    Path::new("/usr/bin/clockctrl-login").exists() || paths::test_dir().is_some()
}

thread_local! {
    static WRITTEN: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// Writes down what is due (login-alarms, see data/wake/clockctrl-wake). [on] false: nothing rings at the login screen.
pub fn write(d: &ClockData, now_ms: i64, on: bool) {
    if !installed() {
        return;
    }
    let text = list(d, now_ms, on);
    if WRITTEN.with(|w| w.borrow().as_ref() == Some(&text)) {
        return;
    }
    let whole = format!("1 {} {} {}\n{text}", now_ms.div_euclid(1000).max(1), d.alarm_volume.clamp(0, 100), u8::from(crate::data::tz::is_24h()));
    if paths::write_atomic(&paths::state_dir().join("login-alarms"), whole.as_bytes()).is_ok() {
        WRITTEN.with(|w| w.replace(Some(text)));
    }
}

/// "AT KIND SUM SOUND VIBRATE RING SNOOZE LOUDER" for what is due in the next days, the first ones first.
fn list(d: &ClockData, now_ms: i64, on: bool) -> String {
    if !on {
        return String::new();
    }
    let end = now_ms + DAYS * DAY * 1000;
    let (ring, snooze) = (d.ring_minutes.clamp(1, 60), d.snooze_minutes.clamp(1, 60));
    let mut out: Vec<(i64, String)> = vec![];
    let mut add = |at: i64, kind: i32, sum: bool, sound: bool, vibrate: bool, louder: i32| {
        if at > now_ms && at <= end {
            let s = at.div_euclid(1000);
            out.push((at, format!("{s} {kind} {} {} {} {ring} {snooze} {}\n", u8::from(sum), u8::from(sound), u8::from(vibrate), louder.clamp(0, 600))));
        }
    };
    let louder = |a: &crate::data::model::Alarm| if a.sunrise_minutes > 0 { d.gradual_seconds.max(SUNRISE_FADE_SECONDS) } else { d.gradual_seconds };
    for a in d.alarms.iter().filter(|a| a.enabled) {
        let mut from = now_ms;
        while let Some(at) = a.next(from).filter(|at| *at <= end) {
            add(at, 1, a.challenge > 0, a.ringtone.as_deref() != Some(""), a.vibrate, louder(a));
            if !a.repeating() {
                break;
            }
            from = at;
        }
    }
    for s in &d.snoozed {
        if let Some(a) = d.alarm(s.id) {
            add(s.until, 2, a.challenge > 0, a.ringtone.as_deref() != Some(""), a.vibrate, louder(a));
        }
    }
    for t in d.timers.iter().filter(|t| t.running()) {
        add(t.end_at, 3, false, d.timer_ringtone.as_deref() != Some(""), d.timer_vibrate, 0);
    }
    out.sort();
    out.into_iter().take(LINES).map(|(_, l)| l).collect()
}

/// One thing to do about what was due while ClockCtrl wasn't running.
#[derive(Clone, Debug, PartialEq)]
enum Do {
    /// Rang and is done with: a one-time alarm switches off.
    Done(i32),
    Snooze(i32, i64),
    /// Rings (on), since that time.
    Ring(i32, i64),
    Missed(i32, i64),
    /// A snoozed alarm that was stopped there, or that nobody stopped (true).
    SnoozeOver(i32, i64, bool),
    TimerOver(i32, i64, bool),
}

/// What the login screen did about something due at [at] (ms). It is another user's word: only what it can mean counts.
/// An alarm with a sum can't have been stopped there, and a snooze is at most as long as it is set.
fn told(done: &Done, at: i64, sum: bool, now: i64, snooze_minutes: i32) -> Option<State> {
    let s = *done.get(&at.div_euclid(1000))?;
    let longest = now.div_euclid(1000) + i64::from(snooze_minutes.clamp(1, 60)) * 60;
    match s {
        State::Stopped if sum => None,
        State::Snoozed(until) if until <= at.div_euclid(1000) || until > longest => None,
        s => Some(s),
    }
}

/// [from]: the time ClockCtrl last waited for (ms); before it nothing was due.
fn settle(d: &ClockData, from: Option<i64>, done: &Done, now: i64) -> Vec<Do> {
    let limit = i64::from(d.ring_minutes.clamp(1, 60)) * 60_000;
    let mut out = vec![];
    // Since when it would ring now, if nobody stopped it.
    let judge = |id: i32, at: i64, state: Option<State>| match state {
        Some(State::Stopped) => Do::Done(id),
        Some(State::Missed) => Do::Missed(id, at),
        Some(State::Snoozed(until)) if until * 1000 > now => Do::Snooze(id, until * 1000),
        Some(State::Snoozed(until)) if now - until * 1000 < limit => Do::Ring(id, until * 1000),
        None if now - at < limit => Do::Ring(id, at),
        _ => Do::Missed(id, at),
    };
    if let Some(from) = from.filter(|f| *f < now) {
        for a in d.alarms.iter().filter(|a| a.enabled) {
            let Some(mut at) = a.next(from - 1).filter(|at| *at <= now) else { continue };
            // Of several days only the last one counts.
            if a.repeating() {
                if now - at > DAYS * DAY * 1000 {
                    at = a.next(now - DAYS * DAY * 1000).filter(|t| *t <= now).unwrap_or(at);
                }
                while let Some(t) = a.next(at).filter(|t| *t <= now) {
                    at = t;
                }
            }
            out.push(judge(a.id, at, told(done, at, a.challenge > 0, now, d.snooze_minutes)));
        }
    }
    for s in d.snoozed.iter().filter(|s| s.until <= now) {
        let Some(a) = d.alarm(s.id) else { continue };
        match told(done, s.until, a.challenge > 0, now, d.snooze_minutes) {
            Some(State::Stopped) => out.push(Do::SnoozeOver(s.id, s.until, false)),
            Some(State::Missed) => out.push(Do::SnoozeOver(s.id, s.until, true)),
            Some(State::Snoozed(until)) => out.push(Do::Snooze(s.id, until * 1000)),
            // (The scheduler rings it, or says that it was missed.)
            None => {}
        }
    }
    for t in d.timers.iter().filter(|t| t.running() && t.end_at <= now) {
        match told(done, t.end_at, false, now, d.snooze_minutes) {
            Some(State::Stopped) => out.push(Do::TimerOver(t.id, t.end_at, false)),
            Some(State::Missed) => out.push(Do::TimerOver(t.id, t.end_at, true)),
            _ => {}
        }
    }
    // One rings, the latest; the others are missed ones.
    let last = out.iter().filter_map(|x| if let Do::Ring(id, at) = x { Some((*at, *id)) } else { None }).max();
    for x in &mut out {
        if let Do::Ring(id, at) = *x
            && last != Some((at, id))
        {
            *x = Do::Missed(id, at);
        }
    }
    // The ring comes when everything else is written down.
    out.sort_by_key(|x| matches!(x, Do::Ring(..)));
    out
}

/// Once, when ClockCtrl starts and before it plans anything: goes on with what was due meanwhile.
pub fn catch_up(now: i64) {
    let from = crate::svc::wake::last();
    let done = read_done().unwrap_or_default();
    let d = crate::data::store::get();
    let mut missed = vec![];
    let mut timers = 0;
    for x in settle(&d, from, &done, now) {
        let label = |id: i32| d.alarm(id).map(|a| a.label.clone()).unwrap_or_default();
        match x {
            Do::Done(id) => ops::after_ring(id),
            Do::Snooze(id, until) => {
                let fresh = !d.snoozed.iter().any(|s| s.id == id && s.until <= now);
                if fresh {
                    ops::after_ring(id);
                }
                ops::snooze_alarm(id, until);
                if let Some(a) = d.alarm(id).filter(|_| until > now) {
                    notify::snoozed(id, &a.label, until, a.challenge);
                }
            }
            Do::Missed(id, at) => {
                ops::after_ring(id);
                missed.push((at, label(id)));
            }
            Do::SnoozeOver(id, at, nobody) => {
                ops::cancel_snooze(id);
                if nobody {
                    missed.push((at, label(id)));
                }
            }
            Do::TimerOver(id, at, nobody) => {
                ops::set_timer_ringing(id);
                ops::clear_ringing(id);
                if nobody {
                    timers += 1;
                    missed.push((at, d.timer(id).map(|t| t.label.clone()).unwrap_or_default()));
                }
            }
            Do::Ring(id, since) => ring::ring_alarm_since(id, since),
        }
    }
    missed.sort();
    if !missed.is_empty() {
        notify::missed_meanwhile(&missed, timers == missed.len());
    }
}

/// What the login screen wrote down: a plain file in a folder that only root can put there, of the folder's owner.
fn read_done() -> Option<Done> {
    let run = crate::test_env_os("CLOCKCTRL_LOGIN_RUN").map(std::path::PathBuf::from);
    if run.is_none() && paths::test_dir().is_some() {
        return None;
    }
    let root = run.is_none();
    let run = run.unwrap_or_else(|| "/run/clockctrl".into());
    use std::io::Read;
    use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
    if root && std::fs::symlink_metadata(&run).ok().filter(|m| m.is_dir())?.uid() != 0 {
        return None;
    }
    let folder = std::fs::symlink_metadata(run.join("done")).ok().filter(|m| m.is_dir())?;
    let f = std::fs::OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC).open(run.join("done").join(unsafe { libc::getuid() }.to_string())).ok()?;
    let m = f.metadata().ok()?;
    if !m.is_file() || m.uid() != folder.uid() {
        return None;
    }
    let mut text = String::new();
    f.take(4096).read_to_string(&mut text).ok()?;
    Some(book::read_done(&text))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::model::{Alarm, Snooze, Timer};

    const MIN: i64 = 60_000;

    fn daily(id: i32, hour: i32) -> Alarm {
        Alarm { id, hour, days: vec![1, 2, 3, 4, 5, 6, 7], ..Default::default() }
    }

    #[test]
    fn numbers_and_no_names() {
        let now = 1_798_000_000_000;
        let mut d = ClockData { alarms: vec![Alarm { label: "secret".into(), challenge: 2, ..daily(1, 7) }, Alarm { enabled: false, ..daily(2, 8) }], ..Default::default() };
        d.timers = vec![Timer { id: 3, label: "eggs".into(), end_at: now + 5 * MIN, ..Default::default() }, Timer { id: 4, ..Default::default() }];
        d.snoozed = vec![Snooze { id: 1, until: now + 6 * MIN }];
        let t = list(&d, now, true);
        assert!(t.bytes().all(|b| b.is_ascii_digit() || b == b' ' || b == b'\n'), "{t}");
        let lines: Vec<&str> = t.lines().collect();
        assert_eq!(lines[0], format!("{} 3 0 1 1 10 10 0", (now + 5 * MIN) / 1000));
        assert_eq!(lines[1], format!("{} 2 1 1 1 10 10 30", (now + 6 * MIN) / 1000));
        assert_eq!(lines.len(), 2 + 8, "eight mornings");
        // The login screen's side reads all of it.
        assert_eq!(book::Due::read(&format!("1 {} 80 1\n{t}", now / 1000)).unwrap().entries.len(), 10);
        d.alarms.extend((10..13).map(|i| daily(i, 9)));
        assert_eq!(list(&d, now, true).lines().count(), LINES);
        assert_eq!(list(&d, now, false), "");
    }

    #[test]
    fn goes_on_with_what_happened() {
        let day = 1_798_000_000_000;
        let a = daily(1, 7);
        let at = a.next(day).unwrap();
        let d = ClockData { alarms: vec![a.clone()], ..Default::default() };
        let now = at + 3 * MIN;
        let (s, none) = (at / 1000, Done::new());
        let does = |d: &ClockData, done: &Done, now: i64| settle(d, Some(at), done, now);
        // Nothing was due, or ClockCtrl never waited for anything.
        assert_eq!(does(&d, &none, at - MIN), []);
        assert_eq!(settle(&d, None, &none, now), []);
        // Still ringing; too late; stopped; snoozed.
        assert_eq!(does(&d, &none, now), [Do::Ring(1, at)]);
        assert_eq!(does(&d, &none, at + 10 * MIN), [Do::Missed(1, at)]);
        assert_eq!(does(&d, &Done::from([(s, State::Stopped)]), now), [Do::Done(1)]);
        assert_eq!(does(&d, &Done::from([(s, State::Missed)]), now), [Do::Missed(1, at)]);
        assert_eq!(does(&d, &Done::from([(s, State::Snoozed(s + 600))]), now), [Do::Snooze(1, at + 10 * MIN)]);
        assert_eq!(does(&d, &Done::from([(s, State::Snoozed(s + 120))]), now), [Do::Ring(1, at + 2 * MIN)]);
        // Not to be believed: a snooze of days, one before the alarm, another time; and a sum that wasn't solved.
        for x in [Done::from([(s, State::Snoozed(s + 900_000))]), Done::from([(s, State::Snoozed(s - 5))]), Done::from([(s + 1, State::Stopped)])] {
            assert_eq!(does(&d, &x, now), [Do::Ring(1, at)]);
        }
        let sum = ClockData { alarms: vec![Alarm { challenge: 1, ..a.clone() }], ..Default::default() };
        assert_eq!(does(&sum, &Done::from([(s, State::Stopped)]), now), [Do::Ring(1, at)]);
        // Off for three days: the last morning counts, once.
        let later = a.next(a.next(at).unwrap()).unwrap();
        assert_eq!(does(&d, &none, later + MIN), [Do::Ring(1, later)]);
        assert_eq!(does(&d, &none, later + 60 * MIN), [Do::Missed(1, later)]);
        // Two at once: the later one rings, the other one is missed.
        let two = ClockData { alarms: vec![a.clone(), Alarm { minute: 2, ..daily(2, 7) }], ..Default::default() };
        assert_eq!(does(&two, &none, now), [Do::Missed(1, at), Do::Ring(2, at + 2 * MIN)]);
    }

    #[test]
    fn snoozes_and_timers_too() {
        let now = 1_798_000_600_000;
        let s = now / 1000 - 60;
        let d = ClockData { alarms: vec![Alarm { enabled: false, ..daily(1, 7) }], snoozed: vec![Snooze { id: 1, until: now - MIN }], timers: vec![Timer { id: 5, length_ms: MIN, end_at: now - MIN + 250, ..Default::default() }], ..Default::default() };
        assert_eq!(settle(&d, None, &Done::new(), now), []);
        assert_eq!(settle(&d, None, &Done::from([(s, State::Stopped)]), now), [Do::SnoozeOver(1, now - MIN, false), Do::TimerOver(5, now - MIN + 250, false)]);
        assert_eq!(settle(&d, None, &Done::from([(s, State::Missed)]), now), [Do::SnoozeOver(1, now - MIN, true), Do::TimerOver(5, now - MIN + 250, true)]);
        assert_eq!(settle(&d, None, &Done::from([(s, State::Snoozed(s + 600))]), now), [Do::Snooze(1, (s + 600) * 1000)]);
    }
}
