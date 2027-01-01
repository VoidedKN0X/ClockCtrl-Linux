// SPDX-License-Identifier: GPL-3.0-only
//! What is due at the login screen, and what was done with it. All numbers, no names.
//!
//! /run/clockctrl/due/UID, written by the wake helper (root) from what that person's ClockCtrl wrote down:
//!   "1 WRITTEN VOLUME 24H", then "AT KIND SUM SOUND VIBRATE RING SNOOZE LOUDER" per line.
//! /run/clockctrl/done/UID, written here and read by that person's ClockCtrl after the login:
//!   "AT STATE UNTIL" per line; AT is the time from the first file, also after a snooze.
//! Times are seconds since 1970.

use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub at: i64,
    pub timer: bool,
    /// Has a sum to dismiss: it can only be snoozed here.
    pub sum: bool,
    pub sound: bool,
    pub vibrate: bool,
    pub ring_minutes: i64,
    pub snooze_minutes: i64,
    pub louder: i32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Due {
    pub written: i64,
    pub volume: i32,
    pub h24: bool,
    pub entries: Vec<Entry>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum State {
    Stopped,
    /// Rings again at this time.
    Snoozed(i64),
    Missed,
}

pub type Done = BTreeMap<i64, State>;

/// The numbers of a line, when there are [n] of them and nothing else.
fn numbers(line: &str, n: usize) -> Option<Vec<i64>> {
    let v: Vec<i64> = line.split(' ').map(|x| Some(x).filter(|x| !x.is_empty() && x.len() <= 11 && x.bytes().all(|b| b.is_ascii_digit())).and_then(|x| x.parse().ok())).collect::<Option<_>>()?;
    (v.len() == n).then_some(v)
}

impl Due {
    pub fn read(text: &str) -> Option<Due> {
        let mut lines = text.lines();
        let head = numbers(lines.next()?, 4).filter(|h| h[0] == 1)?;
        let mut due = Due { written: head[1], volume: head[2].clamp(0, 100) as i32, h24: head[3] == 1, entries: vec![] };
        for v in lines.take(16).filter_map(|l| numbers(l, 8)) {
            let e = Entry { at: v[0], timer: v[1] == 3, sum: v[2] == 1, sound: v[3] == 1, vibrate: v[4] == 1, ring_minutes: v[5].clamp(1, 60), snooze_minutes: v[6].clamp(1, 60), louder: v[7].clamp(0, 600) as i32 };
            // Two at the same second ring as one, and what is asked of one of them counts for both.
            match due.entries.iter_mut().find(|x| x.at == e.at) {
                Some(x) => {
                    x.timer &= e.timer;
                    x.sum |= e.sum;
                    x.sound |= e.sound;
                    x.vibrate |= e.vibrate;
                }
                None => due.entries.push(e),
            }
        }
        Some(due)
    }
}

pub fn read_done(text: &str) -> Done {
    text.lines()
        .take(64)
        .filter_map(|l| numbers(l, 3))
        .filter_map(|v| Some((v[0], match v[1] {
            1 => State::Stopped,
            2 => State::Snoozed(v[2]),
            3 => State::Missed,
            _ => return None,
        })))
        .collect()
}

/// The newest 32 of them.
pub fn write_done(done: &Done) -> String {
    let skip = done.len().saturating_sub(32);
    done.iter()
        .skip(skip)
        .map(|(at, s)| match s {
            State::Stopped => format!("{at} 1 0\n"),
            State::Snoozed(until) => format!("{at} 2 {until}\n"),
            State::Missed => format!("{at} 3 0\n"),
        })
        .collect()
}

/// One person's alarms and timers.
#[derive(Clone, Debug, Default)]
pub struct Person {
    pub uid: u32,
    pub due: Due,
    pub done: Done,
}

/// Which one: the person's, and its time.
pub type Key = (u32, i64);

#[derive(Debug, PartialEq)]
pub struct Plan {
    /// Rings now.
    pub ring: Option<Key>,
    /// Too late, or something later rings instead.
    pub missed: Vec<Key>,
    /// Look again at this time.
    pub next: Option<i64>,
    /// Something was snoozed here: the phone stays awake for it, nobody could wake it.
    pub snoozed: bool,
}

/// What to do at [now]. One rings at a time, the latest; after a jump of the clock the others are missed ones, never one
/// ring after the other. A clock that stands before the time ClockCtrl wrote its list isn't set yet: nothing is due.
pub fn plan(people: &[Person], now: i64) -> Plan {
    let mut p = Plan { ring: None, missed: vec![], next: None, snoozed: false };
    let mut late = vec![];
    let mut next = |t: i64| p.next = Some(p.next.map_or(t, |n| n.min(t)));
    for x in people {
        let set = now >= x.due.written;
        if !set && !x.due.entries.is_empty() {
            next(x.due.written);
        }
        for e in &x.due.entries {
            let at = match x.done.get(&e.at) {
                None => e.at,
                Some(State::Snoozed(until)) => {
                    p.snoozed = true;
                    *until
                }
                Some(_) => continue,
            };
            if !set {
                continue;
            }
            if at > now {
                next(at);
            } else {
                late.push((at, now - at < e.ring_minutes * 60, (x.uid, e.at)));
            }
        }
    }
    late.sort();
    if let Some((_, true, key)) = late.last() {
        p.ring = Some(*key);
        late.pop();
    }
    p.missed = late.into_iter().map(|(_, _, key)| key).collect();
    p
}

#[cfg(test)]
mod tests {
    use super::*;

    const T: i64 = 1_798_000_000;

    fn person(uid: u32, lines: &str) -> Person {
        Person { uid, due: Due::read(&format!("1 {T} 80 1\n{lines}")).unwrap(), done: Done::new() }
    }

    #[test]
    fn only_whole_lines_of_numbers() {
        let d = Due::read(&format!("1 {T} 80 0\n{} 1 1 0 1 10 5 30\nx 1 0 1 1 10 10 30\n{} 3 0 1 1 10 10\n{} 3 0 1 0 99 0 9999 \n{} 3 0 1 0 99 0 9999\n", T + 60, T + 61, T + 62, T + 63)).unwrap();
        assert_eq!((d.written, d.volume, d.h24, d.entries.len()), (T, 80, false, 2));
        assert_eq!(d.entries[0], Entry { at: T + 60, timer: false, sum: true, sound: false, vibrate: true, ring_minutes: 10, snooze_minutes: 5, louder: 30 });
        assert_eq!((d.entries[1].timer, d.entries[1].ring_minutes, d.entries[1].snooze_minutes, d.entries[1].louder), (true, 60, 1, 600));
        for bad in ["", "\n", "2 1 80 1\n", "1 1 80\n", "1 -1 80 1\n", "1 123456789012 80 1\n", "<html>"] {
            assert_eq!(Due::read(bad), None, "{bad}");
        }
        // An alarm with a sum and a timer at the same second: the sum counts for both.
        let d = Due::read(&format!("1 {T} 80 1\n{0} 3 0 1 0 10 10 0\n{0} 1 1 0 1 10 10 0\n", T + 60)).unwrap();
        assert_eq!(d.entries.len(), 1);
        assert!(!d.entries[0].timer && d.entries[0].sum && d.entries[0].sound && d.entries[0].vibrate);
    }

    #[test]
    fn what_was_done_comes_back_the_same() {
        let d = Done::from([(T, State::Stopped), (T + 1, State::Snoozed(T + 600)), (T + 2, State::Missed)]);
        assert_eq!(read_done(&write_done(&d)), d);
        assert_eq!(read_done("1 9 0\n5 1\n7 2 x\n8 1 0\n"), Done::from([(8, State::Stopped)]));
        let many: Done = (0..40).map(|i| (T + i, State::Stopped)).collect();
        assert_eq!(read_done(&write_done(&many)).keys().next(), Some(&(T + 8)));
    }

    #[test]
    fn rings_once_and_goes_on_after_a_snooze() {
        let mut p = person(1000, &format!("{} 1 0 1 1 10 10 30\n{} 1 0 1 1 10 10 30\n", T + 100, T + 90_000));
        assert_eq!(plan(&[p.clone()], T + 99), Plan { ring: None, missed: vec![], next: Some(T + 100), snoozed: false });
        let at = (1000, T + 100);
        for now in [T + 100, T + 699] {
            assert_eq!(plan(&[p.clone()], now), Plan { ring: Some(at), missed: vec![], next: Some(T + 90_000), snoozed: false });
        }
        assert_eq!(plan(&[p.clone()], T + 700).missed, [at]);
        p.done.insert(T + 100, State::Snoozed(T + 750));
        assert_eq!(plan(&[p.clone()], T + 749), Plan { ring: None, missed: vec![], next: Some(T + 750), snoozed: true });
        assert_eq!(plan(&[p.clone()], T + 750).ring, Some(at));
        p.done.insert(T + 100, State::Stopped);
        assert_eq!(plan(&[p], T + 751), Plan { ring: None, missed: vec![], next: Some(T + 90_000), snoozed: false });
    }

    #[test]
    fn a_clock_that_jumps() {
        let (a, b) = (person(1000, &format!("{} 1 0 1 1 10 10 30\n{} 1 0 1 1 10 10 30\n", T + 100, T + 200)), person(1001, &format!("{} 3 0 1 1 10 10 0\n", T + 150)));
        let both = [a, b];
        // Not set yet, back in 1970: nothing rings and nothing is missed.
        assert_eq!(plan(&both, 2_000_000), Plan { ring: None, missed: vec![], next: Some(T), snoozed: false });
        // Set, and three are due: the latest rings, the others are missed.
        let p = plan(&both, T + 250);
        assert_eq!((p.ring, p.missed), (Some((1000, T + 200)), vec![(1000, T + 100), (1001, T + 150)]));
        // Set back by an hour while it rings: nothing is due any more (main.rs lets it ring on), and nothing is missed.
        // (Times are UTC: summer time begins and ends without any jump here.)
        let p = plan(&both, T + 250 - 3600);
        assert_eq!((p.ring, p.missed.len(), p.next), (None, 0, Some(T)));
        // Hours too late: nothing rings any more.
        let p = plan(&both, T + 9000);
        assert_eq!((p.ring, p.missed.len()), (None, 3));
    }
}
