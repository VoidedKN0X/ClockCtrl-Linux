// SPDX-License-Identifier: GPL-3.0-only
//! Alarms, timers, the stopwatch and world clock in one JSON file (ClockStore.kt). Alarms must be
//! readable without the keyring or the app lock, so the file isn't encrypted; it is readable only
//! by you (0600, in a 0700 folder).
//!
//! A file that is there but can't be read is never written over: a copy of it is kept first (intact.rs),
//! and what can still be read of it goes on.

use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::data::model::ClockData;
use crate::data::paths;
use crate::events::{self, Event};

static DATA: Mutex<Option<ClockData>> = Mutex::new(None);
/// Saves happen one after another.
static WRITE: Mutex<()> = Mutex::new(());
/// The last save failed: what is in memory works, but only for as long as ClockCtrl runs.
static UNSAVED: AtomicBool = AtomicBool::new(false);

/// The Alarms and Timer tabs say so.
pub fn unsaved() -> bool {
    UNSAVED.load(Ordering::SeqCst)
}

/// Tries the failed save again.
pub fn save_again() -> bool {
    let ok = write(&get());
    events::send(Event::Clock);
    ok
}

pub fn file() -> PathBuf {
    paths::files_dir().join("clock.json")
}

/// Reads [base]. A missing file is normal (first start) and gives empty data.
fn read(base: &std::path::Path) -> ClockData {
    let (d, state) = crate::intact::load_checked(base);
    if state.suspect() { mend(d) } else { d }
}

/// Of a damaged file: an alarm or timer whose number was lost, or is there twice, gets a new one. So does one with a
/// number no phone ever gets to, as damage leaves it: counting on from there would come to an end.
fn mend(mut d: ClockData) -> ClockData {
    const TOP: i32 = 1_000_000_000;
    let top = d.alarms.iter().map(|a| a.id).chain(d.timers.iter().map(|t| t.id)).filter(|i| *i <= TOP).max().unwrap_or(0);
    d.next_id = if d.next_id > TOP { top + 1 } else { d.next_id.max(top + 1) }.max(1);
    let mut seen = std::collections::HashSet::new();
    for id in d.alarms.iter_mut().map(|a| &mut a.id).chain(d.timers.iter_mut().map(|t| &mut t.id)) {
        if *id < 1 || *id > TOP || !seen.insert(*id) {
            *id = d.next_id;
            seen.insert(*id);
            d.next_id += 1;
        }
    }
    d
}

pub fn get() -> ClockData {
    let mut g = DATA.lock().unwrap_or_else(|e| e.into_inner());
    if g.is_none() {
        *g = Some(read(&file()));
    }
    g.clone().unwrap_or_default()
}

fn write(d: &ClockData) -> bool {
    write_to(&file(), d)
}

fn write_to(p: &std::path::Path, d: &ClockData) -> bool {
    let _w = WRITE.lock().unwrap_or_else(|e| e.into_inner());
    let ok = crate::saved::tell(serde_json::to_vec(d).map_err(std::io::Error::other).and_then(|b| crate::intact::write(p, &b)));
    UNSAVED.store(!ok, Ordering::SeqCst);
    ok
}

/// Changes the data and saves it at once (small file, atomic write).
pub fn update(f: impl FnOnce(&mut ClockData)) -> ClockData {
    let next = {
        get();
        let mut g = DATA.lock().unwrap_or_else(|e| e.into_inner());
        let d = g.get_or_insert_with(ClockData::default);
        f(d);
        d.clone()
    };
    write(&next);
    events::send(Event::Clock);
    next
}

/// Changes the data at once and saves it a moment later on a worker thread (the stopwatch
/// buttons in the app, so a tap never waits for the disk). The save writes the newest data.
pub fn update_deferred(f: impl FnOnce(&mut ClockData)) -> ClockData {
    let next = {
        get();
        let mut g = DATA.lock().unwrap_or_else(|e| e.into_inner());
        let d = g.get_or_insert_with(ClockData::default);
        f(d);
        d.clone()
    };
    events::send(Event::Clock);
    std::thread::spawn(|| {
        let before = unsaved();
        write(&get());
        if unsaved() != before {
            events::send(Event::Clock);
        }
    });
    next
}

pub fn new_id() -> i32 {
    let mut id = 0;
    update(|d| {
        id = d.next_id;
        d.next_id += 1;
    });
    id
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An alarm that can't be saved is said until it is saved after all.
    #[test]
    fn an_unsaved_change_is_known() {
        let d = std::env::temp_dir().join(format!("clockctrl-unsaved-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let p = d.join("clock.json");
        // (A folder with something in it is in the way.)
        std::fs::create_dir_all(p.join("x")).unwrap();
        let data = ClockData { next_id: 7, ..Default::default() };
        assert!(!write_to(&p, &data) && unsaved());
        std::fs::remove_dir_all(&p).unwrap();
        assert!(write_to(&p, &data) && !unsaved());
        assert_eq!(read(&p).next_id, 7);
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn a_broken_file_is_kept() {
        let dir = std::env::temp_dir().join(format!("clockctrl-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let base = dir.join("clock.json");
        let copies = || std::fs::read_dir(&dir).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().starts_with("clock.json.unreadable-")).count();
        assert_eq!(read(&base), ClockData::default());
        assert_eq!(copies(), 0);
        std::fs::write(&base, b"{not json").unwrap();
        assert_eq!(read(&base), ClockData::default());
        assert_eq!(copies(), 1);
        assert_eq!(std::fs::read(&base).unwrap(), b"{not json");
        std::fs::write(&base, br#"{"alarms":[{"id":3,"hour":6,"minute":15,"days":[1,2]}],"nextId":4,"unknown":1}"#).unwrap();
        let d = read(&base);
        assert_eq!(d.alarms[0].id, 3);
        assert_eq!(d.alarms[0].days, vec![1, 2]);
        assert!(d.alarms[0].vibrate);
        assert_eq!(d.snooze_minutes, 10);
        assert_eq!(copies(), 1);
        // One bad row or field costs only itself; numbers stay different from each other.
        std::fs::write(&base, br#"{"alarms":[{"id":3,"hour":6,"minute":15},{"id":"x","hour":8,"minute":5},7],"timers":[{"id":3,"lengthMs":60000}],"nextId":"?","cities":["Europe/Brussels"]}"#).unwrap();
        let d = read(&base);
        assert_eq!(copies(), 2);
        assert_eq!(d.cities, vec!["Europe/Brussels"]);
        assert!(d.alarms.iter().any(|a| a.id == 3 && a.hour == 6 && a.minute == 15));
        assert!(d.alarms.iter().any(|a| a.hour == 8 && a.minute == 5));
        assert_eq!(d.timers[0].length_ms, 60000);
        let ids: std::collections::HashSet<i32> = d.alarms.iter().map(|a| a.id).chain(d.timers.iter().map(|t| t.id)).collect();
        assert_eq!(ids.len(), d.alarms.len() + d.timers.len());
        assert!(ids.iter().all(|i| *i > 0 && *i < d.next_id));
        // The highest number there is: no counting on from there.
        std::fs::write(&base, br#"{"alarms":[{"id":2147483647,"hour":6},{"id":"x","hour":8},{"id":5,"hour":9}],"nextId":2147483647}"#).unwrap();
        let d = read(&base);
        let mut ids: Vec<i32> = d.alarms.iter().map(|a| a.id).collect();
        ids.sort();
        assert_eq!((ids, d.next_id), (vec![5, 6, 7], 8));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
