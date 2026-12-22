// SPDX-License-Identifier: GPL-3.0-only
//! The "upcoming alarm" notice (Upcoming.kt): a quiet notification some time before an alarm
//! rings, with a button to skip that ring, for the morning you're up before your alarm. Its
//! moment is on the scheduler's ordinary timer and is never handed to the wake helper, so it
//! costs no battery: a sleeping phone shows it when it next wakes.

use std::cell::RefCell;
use std::collections::HashMap;

use crate::data::model::ClockData;
use crate::svc::notify;

/// The choices in Settings, in minutes (0: no notice).
pub const CHOICES: [i32; 4] = [0, 30, 60, 120];

/// When to show the notice for a ring at [ring_at] (epoch ms): [minutes] before it, or right
/// away when that moment has passed already (an alarm set for half an hour from now). None: no
/// notice (turned off, or it has rung).
pub fn notice_at(ring_at: i64, minutes: i32, now: i64) -> Option<i64> {
    if minutes <= 0 || now >= ring_at {
        return None;
    }
    Some((ring_at - minutes as i64 * 60_000).max(now))
}

/// Whether the notice is due at [now]: within [minutes] before the ring.
pub fn due(ring_at: i64, minutes: i32, now: i64) -> bool {
    minutes > 0 && now < ring_at && ring_at - now <= minutes as i64 * 60_000
}

/// What to do about the notices at [now], given which ring each alarm's notice was shown for:
/// (alarm id, ring) to show, and alarm ids whose notice goes away (another ring, no ring, rung,
/// or the sunrise has taken over).
pub fn decide(d: &ClockData, shown: &HashMap<i32, i64>, now: i64) -> (Vec<(i32, i64)>, Vec<i32>) {
    let mut show = vec![];
    let mut keep: HashMap<i32, i64> = HashMap::new();
    for a in d.alarms.iter().filter(|a| a.enabled) {
        let Some(ring_at) = a.next(now) else { continue };
        if !due(ring_at, d.upcoming_minutes, now) {
            continue;
        }
        // The sunrise has its own notification (with the same button) from its start.
        let sunrise_on = a.sunrise_minutes > 0 && ring_at - now <= a.sunrise_minutes as i64 * 60_000;
        if shown.get(&a.id) == Some(&ring_at) {
            if !sunrise_on {
                keep.insert(a.id, ring_at);
            }
        } else if !sunrise_on {
            show.push((a.id, ring_at));
        }
    }
    let gone = shown.keys().filter(|id| !keep.contains_key(id)).copied().collect();
    (show, gone)
}

thread_local! {
    /// Which ring each alarm's notice was shown for, so one you swiped away doesn't come back.
    /// (ring, whether the notification is still ours to take away.)
    static SHOWN: RefCell<HashMap<i32, (i64, bool)>> = RefCell::new(HashMap::new());
}

/// Shows the notices that are due and takes away the ones that no longer apply. Called by the
/// scheduler whenever it works everything out again.
pub fn sync(d: &ClockData, now: i64) {
    let rings: HashMap<i32, i64> = SHOWN.with(|s| s.borrow().iter().map(|(k, v)| (*k, v.0)).collect());
    let (show, gone) = decide(d, &rings, now);
    for id in gone {
        // A notice for a ring that is over stays remembered until that ring has passed, so a
        // sunrise taking over doesn't bring it back; the notification itself goes.
        let was = rings.get(&id).copied().unwrap_or(0);
        let still_that_ring = d.alarm(id).is_some_and(|a| a.enabled && a.next(now) == Some(was));
        notify::cancel_upcoming(id);
        SHOWN.with(|s| {
            if still_that_ring {
                if let Some(e) = s.borrow_mut().get_mut(&id) {
                    e.1 = false;
                }
            } else {
                s.borrow_mut().remove(&id);
            }
        });
    }
    for (id, ring_at) in show {
        if SHOWN.with(|s| s.borrow().get(&id).is_some_and(|e| e.0 == ring_at)) {
            continue;
        }
        if let Some(a) = d.alarm(id) {
            notify::upcoming(a, ring_at);
            SHOWN.with(|s| s.borrow_mut().insert(id, (ring_at, true)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::model::Alarm;

    const MIN: i64 = 60_000;

    #[test]
    fn notice_moment() {
        let ring = 10_000 * MIN;
        assert_eq!(notice_at(ring, 120, ring - 300 * MIN), Some(ring - 120 * MIN));
        // Set for half an hour from now: right away.
        assert_eq!(notice_at(ring, 120, ring - 30 * MIN), Some(ring - 30 * MIN));
        assert_eq!(notice_at(ring, 0, ring - 300 * MIN), None);
        assert_eq!(notice_at(ring, 60, ring), None);
        assert!(!due(ring, 60, ring - 61 * MIN));
        assert!(due(ring, 60, ring - 60 * MIN));
        assert!(due(ring, 60, ring - 1));
        assert!(!due(ring, 60, ring));
        assert!(!due(ring, 0, ring - MIN));
    }

    fn data(minutes: i32, alarms: Vec<Alarm>) -> ClockData {
        ClockData { upcoming_minutes: minutes, alarms, ..ClockData::default() }
    }

    #[test]
    fn shown_once_and_taken_away() {
        // Every day at 07:00.
        let a = Alarm { id: 3, hour: 7, minute: 0, days: vec![1, 2, 3, 4, 5, 6, 7], ..Alarm::default() };
        let d = data(60, vec![a.clone()]);
        let start = 1_797_000_000_000;
        let ring = a.next(start).unwrap();
        let none = HashMap::new();
        // Too early: nothing.
        assert_eq!(decide(&d, &none, ring - 61 * MIN), (vec![], vec![]));
        // Due: shown.
        assert_eq!(decide(&d, &none, ring - 59 * MIN), (vec![(3, ring)], vec![]));
        // Shown for this ring already (maybe swiped away): not again, and it stays.
        let shown = HashMap::from([(3, ring)]);
        assert_eq!(decide(&d, &shown, ring - 30 * MIN), (vec![], vec![]));
        // The ring has come: the notice goes.
        assert_eq!(decide(&d, &shown, ring + 1), (vec![], vec![3]));
        // Skipped: the next ring is tomorrow, the notice goes.
        let skipped = data(60, vec![Alarm { skip_until: ring + MIN, ..a.clone() }]);
        assert_eq!(decide(&skipped, &shown, ring - 30 * MIN), (vec![], vec![3]));
        // Switched off, deleted, or notices turned off: gone.
        assert_eq!(decide(&data(60, vec![Alarm { enabled: false, ..a.clone() }]), &shown, ring - 30 * MIN), (vec![], vec![3]));
        assert_eq!(decide(&data(60, vec![]), &shown, ring - 30 * MIN), (vec![], vec![3]));
        assert_eq!(decide(&data(0, vec![a.clone()]), &shown, ring - 30 * MIN), (vec![], vec![3]));
        assert_eq!(decide(&data(0, vec![a.clone()]), &none, ring - 30 * MIN), (vec![], vec![]));
        // A sunrise of 20 minutes takes over from its start: no notice then, a shown one goes.
        let sun = data(60, vec![Alarm { sunrise_minutes: 20, ..a.clone() }]);
        assert_eq!(decide(&sun, &none, ring - 40 * MIN), (vec![(3, ring)], vec![]));
        assert_eq!(decide(&sun, &none, ring - 10 * MIN), (vec![], vec![]));
        assert_eq!(decide(&sun, &shown, ring - 10 * MIN), (vec![], vec![3]));
    }
}
