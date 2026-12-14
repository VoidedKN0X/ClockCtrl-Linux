// SPDX-License-Identifier: GPL-3.0-only
//! Alarms, timers, the stopwatch and world clock in one JSON file (ClockStore.kt). Alarms must be
//! readable without the keyring or the app lock, so the file isn't encrypted; it is readable only
//! by you (0600, in a 0700 folder).
//!
//! A file that is there but can't be read is never written over: it is renamed to
//! clock.unreadable-<now>.json first, so its alarms can still be recovered by hand.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use crate::data::model::ClockData;
use crate::data::paths;
use crate::events::{self, Event};

static DATA: Mutex<Option<ClockData>> = Mutex::new(None);
/// Saves happen one after another.
static WRITE: Mutex<()> = Mutex::new(());

fn file() -> PathBuf {
    paths::files_dir().join("clock.json")
}

pub(crate) fn decode(bytes: &[u8]) -> Option<ClockData> {
    serde_json::from_slice(bytes).ok()
}

/// Reads [base]. A missing file is normal (first start) and gives empty data; a broken one is set
/// aside first.
pub(crate) fn read_or_set_aside(base: &Path, now: i64) -> ClockData {
    let bytes = match std::fs::read(base) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return ClockData::default(),
        Err(_) => {
            set_aside(base, now);
            return ClockData::default();
        }
    };
    match decode(&bytes) {
        Some(d) => d,
        None => {
            set_aside(base, now);
            ClockData::default()
        }
    }
}

pub(crate) fn set_aside(base: &Path, now: i64) -> Option<PathBuf> {
    if !base.exists() {
        return None;
    }
    let target = base.with_file_name(format!("clock.unreadable-{now}.json"));
    std::fs::rename(base, &target).ok().map(|_| target)
}

pub fn get() -> ClockData {
    let mut g = DATA.lock().unwrap_or_else(|e| e.into_inner());
    if g.is_none() {
        *g = Some(read_or_set_aside(&file(), paths::now_ms()));
    }
    g.clone().unwrap_or_default()
}

fn write(d: &ClockData) {
    let _w = WRITE.lock().unwrap_or_else(|e| e.into_inner());
    if let Ok(b) = serde_json::to_vec(d) {
        let _ = paths::write_atomic(&file(), &b);
    }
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
    std::thread::spawn(|| write(&get()));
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

    #[test]
    fn broken_file_is_set_aside() {
        let dir = std::env::temp_dir().join(format!("clockctrl-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let base = dir.join("clock.json");
        assert_eq!(read_or_set_aside(&base, 1), ClockData::default());
        std::fs::write(&base, b"{not json").unwrap();
        assert_eq!(read_or_set_aside(&base, 5), ClockData::default());
        assert!(!base.exists());
        assert!(dir.join("clock.unreadable-5.json").exists());
        std::fs::write(&base, br#"{"alarms":[{"id":3,"hour":6,"minute":15,"days":[1,2]}],"nextId":4,"unknown":1}"#).unwrap();
        let d = read_or_set_aside(&base, 6);
        assert_eq!(d.alarms[0].id, 3);
        assert_eq!(d.alarms[0].days, vec![1, 2]);
        assert!(d.alarms[0].vibrate);
        assert_eq!(d.snooze_minutes, 10);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
