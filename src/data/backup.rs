// SPDX-License-Identifier: GPL-3.0-only
//! Export and import (Backup.kt): alarms files and settings files in the same JSON formats as the
//! Android app, so they move between the two; and the stopwatch laps as CSV or text.

use serde::{Deserialize, Serialize};

use crate::data::model::{parse_date, Alarm, ClockData};

/// A settings or alarms file is a few kilobytes; anything far bigger isn't one.
pub const MAX_BYTES: usize = 512 * 1024;
pub const MAX_ALARMS: usize = 500;

pub const ALARMS_FORMAT: &str = "clockctrl-alarms";
pub const SETTINGS_FORMAT: &str = "clockctrl-settings";
const VERSION: i32 = 1;

/// One alarm in an alarms file: everything but its id and a pending "skip next".
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct BackupAlarm {
    pub hour: i32,
    pub minute: i32,
    pub days: Vec<i32>,
    pub enabled: bool,
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ringtone: Option<String>,
    pub vibrate: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub date: Option<String>,
    pub sunrise_minutes: i32,
    pub challenge: i32,
}

impl Default for BackupAlarm {
    fn default() -> Self {
        BackupAlarm { hour: 0, minute: 0, days: vec![], enabled: true, label: String::new(), ringtone: None, vibrate: true, date: None, sunrise_minutes: 0, challenge: 0 }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct AlarmsBackup {
    pub format: String,
    pub version: i32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub app_version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
    pub alarms: Vec<BackupAlarm>,
}

impl Default for AlarmsBackup {
    fn default() -> Self {
        AlarmsBackup { format: ALARMS_FORMAT.into(), version: VERSION, app_version: None, created_at: None, alarms: vec![] }
    }
}

/// A settings file: never the app lock or its PIN. Every field is optional.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct SettingsBackup {
    pub format: String,
    pub version: i32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub app_version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub week_start: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub show_seconds: Option<bool>,
    /// Android's "Hide in screenshots" / "Hide in recent apps": kept as they are in the file
    /// (Phosh has neither).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hide_screenshots: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hide_recents: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub snooze_minutes: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ring_minutes: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gradual_seconds: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub upcoming_minutes: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timer_vibrate: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cities: Option<Vec<String>>,
}

impl Default for SettingsBackup {
    fn default() -> Self {
        SettingsBackup {
            format: SETTINGS_FORMAT.into(),
            version: VERSION,
            app_version: None,
            created_at: None,
            week_start: None,
            show_seconds: None,
            hide_screenshots: None,
            hide_recents: None,
            snooze_minutes: None,
            ring_minutes: None,
            gradual_seconds: None,
            upcoming_minutes: None,
            timer_vibrate: None,
            cities: None,
        }
    }
}

#[derive(Debug, PartialEq)]
pub enum BackupError {
    NotValid,
    TooNew,
}

pub fn export_alarms(alarms: &[Alarm], app_version: &str, now: &str) -> String {
    let b = AlarmsBackup {
        app_version: Some(app_version.into()),
        created_at: Some(now.into()),
        alarms: alarms
            .iter()
            .map(|a| BackupAlarm { hour: a.hour, minute: a.minute, days: a.days.clone(), enabled: a.enabled, label: a.label.clone(), ringtone: a.ringtone.clone(), vibrate: a.vibrate, date: a.date.clone(), sunrise_minutes: a.sunrise_minutes, challenge: a.challenge })
            .collect(),
        ..Default::default()
    };
    serde_json::to_string_pretty(&b).unwrap_or_default()
}

/// Reads and checks an alarms file; anything out of range makes it invalid rather than half-read.
pub fn parse_alarms(text: &str) -> Result<AlarmsBackup, BackupError> {
    let b: AlarmsBackup = serde_json::from_str(text).map_err(|_| BackupError::NotValid)?;
    if b.format != ALARMS_FORMAT {
        return Err(BackupError::NotValid);
    }
    if b.version > VERSION {
        return Err(BackupError::TooNew);
    }
    if b.alarms.len() > MAX_ALARMS {
        return Err(BackupError::NotValid);
    }
    let ok = b.alarms.iter().all(|a| {
        (0..=23).contains(&a.hour)
            && (0..=59).contains(&a.minute)
            && a.days.iter().all(|d| (1..=7).contains(d))
            && (0..=60).contains(&a.sunrise_minutes)
            && (0..=3).contains(&a.challenge)
            && a.label.chars().count() <= 200
            && a.date.as_deref().is_none_or(|d| parse_date(d).is_some())
    });
    if !ok {
        return Err(BackupError::NotValid);
    }
    Ok(b)
}

/// The alarms of [b] as new alarms with ids from [first_id] on. A one-time alarm on a date that
/// has passed ([today] is yyyy-mm-dd) is switched off; a sound that can't be played here
/// becomes the default alarm sound.
pub fn to_alarms(b: &AlarmsBackup, first_id: i32, today: &str, sound_ok: impl Fn(&str) -> bool) -> Vec<Alarm> {
    b.alarms
        .iter()
        .enumerate()
        .map(|(i, a)| {
            let past = a.days.is_empty() && a.date.as_deref().is_some_and(|d| parse_date(d) < parse_date(today));
            let mut days = a.days.clone();
            days.sort();
            days.dedup();
            Alarm {
                id: first_id + i as i32,
                hour: a.hour,
                minute: a.minute,
                days,
                enabled: a.enabled && !past,
                label: a.label.chars().take(60).collect(),
                ringtone: a.ringtone.as_ref().and_then(|r| if r.is_empty() || sound_ok(r) { Some(r.clone()) } else { None }),
                vibrate: a.vibrate,
                date: if past { None } else { a.date.clone() },
                skip_until: 0,
                sunrise_minutes: a.sunrise_minutes,
                challenge: a.challenge,
            }
        })
        .collect()
}

pub fn export_settings(s: &SettingsBackup) -> String {
    serde_json::to_string_pretty(s).unwrap_or_default()
}

pub fn parse_settings(text: &str) -> Result<SettingsBackup, BackupError> {
    let b: SettingsBackup = serde_json::from_str(text).map_err(|_| BackupError::NotValid)?;
    if b.format != SETTINGS_FORMAT {
        return Err(BackupError::NotValid);
    }
    if b.version > VERSION {
        return Err(BackupError::TooNew);
    }
    Ok(b)
}

/// The alarm and timer settings and cities of [b] applied to [d]; values out of range are left.
pub fn apply_clock_settings(b: &SettingsBackup, d: &mut ClockData, valid_zone: impl Fn(&str) -> bool) {
    if let Some(v) = b.snooze_minutes.filter(|v| (1..=60).contains(v)) {
        d.snooze_minutes = v;
    }
    if let Some(v) = b.ring_minutes.filter(|v| (1..=60).contains(v)) {
        d.ring_minutes = v;
    }
    if let Some(v) = b.gradual_seconds.filter(|v| (0..=300).contains(v)) {
        d.gradual_seconds = v;
    }
    if let Some(v) = b.upcoming_minutes.filter(|v| (0..=720).contains(v)) {
        d.upcoming_minutes = v;
    }
    if let Some(v) = b.timer_vibrate {
        d.timer_vibrate = v;
    }
    if let Some(c) = &b.cities {
        let mut out: Vec<String> = vec![];
        for z in c.iter().filter(|z| valid_zone(z)) {
            if !out.contains(z) && out.len() < 100 {
                out.push(z.clone());
            }
        }
        d.cities = out;
    }
}

// ---------- Laps ----------

/// 1:05:09.07 or 4:32.07.
pub fn duration(ms: i64) -> String {
    crate::data::tz::format_ms(ms, true)
}

fn csv_field(s: &str) -> String {
    if s.contains([',', '"', '\n', '\r']) { format!("\"{}\"", s.replace('"', "\"\"")) } else { s.to_string() }
}

/// The laps as CSV (comma-separated, CRLF), oldest first: lap number, its own time and the total.
pub fn laps_csv(splits: &[i64], header: [&str; 3]) -> String {
    let mut out = header.iter().map(|h| csv_field(h)).collect::<Vec<_>>().join(",") + "\r\n";
    for (i, total) in splits.iter().enumerate() {
        let lap = total - if i == 0 { 0 } else { splits[i - 1] };
        out += &format!("{},{},{}\r\n", i + 1, duration(lap), duration(*total));
    }
    out
}

/// The laps as text lines for the clipboard: "Lap 1\t0:12.34\t0:12.34".
pub fn laps_text(splits: &[i64], lap_name: impl Fn(usize) -> String) -> String {
    splits
        .iter()
        .enumerate()
        .map(|(i, total)| {
            let lap = total - if i == 0 { 0 } else { splits[i - 1] };
            format!("{}\t{}\t{}", lap_name(i + 1), duration(lap), duration(*total))
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alarms_round_trip() {
        let a = Alarm { id: 5, hour: 6, minute: 45, days: vec![1, 3], label: "Gym".into(), sunrise_minutes: 10, challenge: 2, skip_until: 99, ..Default::default() };
        let text = export_alarms(&[a.clone()], "1.0.0", "2026-12-14T08:00:00+01:00");
        let b = parse_alarms(&text).unwrap();
        let back = to_alarms(&b, 40, "2026-12-14", |_| true);
        assert_eq!(back[0], Alarm { id: 40, skip_until: 0, ..a });
        assert_eq!(parse_alarms(r#"{"format":"clockctrl-alarms","version":2}"#), Err(BackupError::TooNew));
        assert_eq!(parse_alarms(r#"{"format":"clockctrl-settings"}"#), Err(BackupError::NotValid));
        assert_eq!(parse_alarms(r#"{"format":"clockctrl-alarms","alarms":[{"hour":24,"minute":0}]}"#), Err(BackupError::NotValid));
        // An Android file: content:// sounds become the default sound, past dates switch off.
        let android = r#"{"format":"clockctrl-alarms","version":1,"alarms":[{"hour":7,"minute":0,"ringtone":"content://media/x","date":"2026-01-02"}]}"#;
        let x = to_alarms(&parse_alarms(android).unwrap(), 1, "2026-12-14", |r| !r.starts_with("content:"));
        assert_eq!(x[0].ringtone, None);
        assert!(!x[0].enabled);
        assert_eq!(x[0].date, None);
    }

    #[test]
    fn settings_apply() {
        let b = parse_settings(r#"{"format":"clockctrl-settings","snoozeMinutes":5,"ringMinutes":99,"cities":["Asia/Tokyo","Bad/Zone","Asia/Tokyo"]}"#).unwrap();
        let mut d = ClockData::default();
        apply_clock_settings(&b, &mut d, |z| z != "Bad/Zone");
        assert_eq!(d.snooze_minutes, 5);
        assert_eq!(d.ring_minutes, 10);
        assert_eq!(d.cities, vec!["Asia/Tokyo".to_string()]);
    }

    #[test]
    fn laps() {
        let csv = laps_csv(&[12_340, 30_000], ["Lap", "Lap time", "Total"]);
        assert_eq!(csv, "Lap,Lap time,Total\r\n1,0:12.34,0:12.34\r\n2,0:17.66,0:30.00\r\n");
        assert_eq!(laps_text(&[1000], |n| format!("Lap {n}")), "Lap 1\t0:01.00\t0:01.00");
    }
}
