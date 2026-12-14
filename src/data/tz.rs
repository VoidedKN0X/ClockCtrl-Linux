// SPDX-License-Identifier: GPL-3.0-only
//! Time zones and the phone's way of showing times (Common.kt): the local zone (followed when
//! it changes), 24 or 12 hours, day names in the app's language and the first day of the week.

use std::sync::Mutex;

use gtk::glib;

use crate::i18n::{f, lang};

static LOCAL: Mutex<Option<(String, glib::TimeZone)>> = Mutex::new(None);

/// The local zone's id ("Europe/Brussels"), read again every time so a change of time zone is
/// followed at once (TZ wins, as everywhere on Linux).
pub fn local_id() -> String {
    if let Ok(tz) = std::env::var("TZ") {
        let tz = tz.trim_start_matches(':').to_string();
        if !tz.is_empty() && !tz.starts_with('/') {
            return tz;
        }
    }
    if let Ok(p) = std::fs::read_link("/etc/localtime") {
        let s = p.to_string_lossy().to_string();
        if let Some(i) = s.find("zoneinfo/") {
            return s[i + 9..].to_string();
        }
    }
    std::fs::read_to_string("/etc/timezone").map(|s| s.trim().to_string()).ok().filter(|s| !s.is_empty()).unwrap_or_else(|| "UTC".into())
}

pub fn local() -> glib::TimeZone {
    let id = local_id();
    let mut g = LOCAL.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((n, z)) = g.as_ref() {
        if *n == id {
            return z.clone();
        }
    }
    let z = glib::TimeZone::from_identifier(Some(&id)).unwrap_or_else(glib::TimeZone::local);
    *g = Some((id, z.clone()));
    z
}

pub fn zone(id: &str) -> Option<glib::TimeZone> {
    glib::TimeZone::from_identifier(Some(id))
}

/// [ms] in [z].
pub fn at(ms: i64, z: &glib::TimeZone) -> glib::DateTime {
    glib::DateTime::from_unix_utc(ms.div_euclid(1000)).and_then(|d| d.to_timezone(z)).or_else(|_| glib::DateTime::now(z)).expect("time")
}

pub fn local_at(ms: i64) -> glib::DateTime {
    at(ms, &local())
}

/// A wall-clock time on a day in [z], in epoch ms (a time skipped by a clock change becomes the
/// first one after it).
pub fn make(z: &glib::TimeZone, y: i32, m: i32, d: i32, h: i32, min: i32) -> Option<i64> {
    glib::DateTime::new(z, y, m, d, h, min, 0.0).ok().map(|t| t.to_unix() * 1000)
}

/// "City/Name" → "Name"; "America/Argentina/Buenos_Aires" → "Buenos Aires".
pub fn city_name(id: &str) -> String {
    id.rsplit('/').next().unwrap_or(id).replace('_', " ")
}

/// The offset from UTC, as the city picker shows it ("UTC+5:30", "UTC").
pub fn offset_label(id: &str, now_ms: i64) -> String {
    let Some(z) = zone(id) else { return id.to_string() };
    let secs = at(now_ms, &z).utc_offset().as_seconds();
    if secs == 0 {
        return "UTC".into();
    }
    let sign = if secs < 0 { '−' } else { '+' };
    let m = secs.abs() / 60;
    if m % 60 == 0 { format!("UTC{sign}{}", m / 60) } else { format!("UTC{sign}{}:{:02}", m / 60, m % 60) }
}

/// Every time zone the phone knows, as Android lists them (no Etc/, SystemV/, US/ or Canada/).
pub fn all_zones() -> Vec<String> {
    let root = std::path::Path::new("/usr/share/zoneinfo");
    let mut out = vec![];
    fn walk(dir: &std::path::Path, prefix: &str, out: &mut Vec<String>) {
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            let id = if prefix.is_empty() { name.clone() } else { format!("{prefix}/{name}") };
            let Ok(ft) = e.file_type() else { continue };
            if ft.is_dir() {
                walk(&e.path(), &id, out);
            } else if prefix.is_empty() {
                // Top-level files (UTC, CET, …) aren't cities.
            } else if name.chars().next().is_some_and(|c| c.is_ascii_uppercase()) && !name.contains('.') {
                out.push(id);
            }
        }
    }
    let Ok(rd) = std::fs::read_dir(root) else { return out };
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        if ["posix", "right", "Etc", "SystemV", "US", "Canada"].contains(&name.as_str()) || !e.file_type().is_ok_and(|t| t.is_dir()) {
            continue;
        }
        walk(&e.path(), &name, &mut out);
    }
    out.sort_by_key(|id| city_name(id));
    out.dedup();
    out
}

// ---------- How times look ----------

/// 24-hour clock, from the phone's setting (GNOME's clock-format; Phosh's top bar uses it too).
pub fn is_24h() -> bool {
    if let Ok(v) = crate::test_env("CLOCKCTRL_24H") {
        return v != "0";
    }
    let Some(src) = gtk::gio::SettingsSchemaSource::default() else { return true };
    if src.lookup("org.gnome.desktop.interface", true).is_none() {
        return true;
    }
    use gtk::gio::prelude::SettingsExt;
    gtk::gio::Settings::new("org.gnome.desktop.interface").string("clock-format") != "12h"
}

fn am_pm(hour: i32) -> &'static str {
    let pm = hour >= 12;
    match lang() {
        "nl" => if pm { "p.m." } else { "a.m." },
        _ => if pm { "PM" } else { "AM" },
    }
}

/// "07:30" (24 h) or "7:30" and the AM/PM marker (12 h).
pub fn clock_parts(hour: i32, minute: i32) -> (String, Option<&'static str>) {
    if is_24h() {
        (format!("{hour:02}:{minute:02}"), None)
    } else {
        let h = if hour % 12 == 0 { 12 } else { hour % 12 };
        (format!("{h}:{minute:02}"), Some(am_pm(hour)))
    }
}

/// "07:30" or "7:30 AM".
pub fn clock_text(hour: i32, minute: i32) -> String {
    let (t, ap) = clock_parts(hour, minute);
    match ap {
        Some(a) => format!("{t} {a}"),
        None => t,
    }
}

/// The local time of [ms], "07:30" or "7:30 AM" (DateFormat.getTimeFormat).
pub fn time_text(ms: i64) -> String {
    let d = local_at(ms);
    clock_text(d.hour(), d.minute())
}

/// ISO day (1 = Monday … 7 = Sunday), short: "Mon", "ma", "lun.", "Mo.".
pub fn day_short(d: i32) -> &'static str {
    let i = ((d - 1).rem_euclid(7)) as usize;
    match lang() {
        "nl" => ["ma", "di", "wo", "do", "vr", "za", "zo"][i],
        "fr" => ["lun.", "mar.", "mer.", "jeu.", "ven.", "sam.", "dim."][i],
        "de" => ["Mo.", "Di.", "Mi.", "Do.", "Fr.", "Sa.", "So."][i],
        _ => ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"][i],
    }
}

/// One letter: "M", "D", "L", …
pub fn day_narrow(d: i32) -> &'static str {
    let i = ((d - 1).rem_euclid(7)) as usize;
    match lang() {
        "nl" => ["M", "D", "W", "D", "V", "Z", "Z"][i],
        "fr" => ["L", "M", "M", "J", "V", "S", "D"][i],
        "de" => ["M", "D", "M", "D", "F", "S", "S"][i],
        _ => ["M", "T", "W", "T", "F", "S", "S"][i],
    }
}

fn day_full(d: i32) -> &'static str {
    let i = ((d - 1).rem_euclid(7)) as usize;
    match lang() {
        "nl" => ["maandag", "dinsdag", "woensdag", "donderdag", "vrijdag", "zaterdag", "zondag"][i],
        "fr" => ["lundi", "mardi", "mercredi", "jeudi", "vendredi", "samedi", "dimanche"][i],
        "de" => ["Montag", "Dienstag", "Mittwoch", "Donnerstag", "Freitag", "Samstag", "Sonntag"][i],
        _ => ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"][i],
    }
}

fn month_full(m: i32) -> &'static str {
    let i = ((m - 1).clamp(0, 11)) as usize;
    match lang() {
        "nl" => ["januari", "februari", "maart", "april", "mei", "juni", "juli", "augustus", "september", "oktober", "november", "december"][i],
        "fr" => ["janvier", "février", "mars", "avril", "mai", "juin", "juillet", "août", "septembre", "octobre", "novembre", "décembre"][i],
        "de" => ["Januar", "Februar", "März", "April", "Mai", "Juni", "Juli", "August", "September", "Oktober", "November", "Dezember"][i],
        _ => ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"][i],
    }
}

/// A day in full (FormatStyle.FULL): "Monday, 14 December 2026", "maandag 14 december 2026".
pub fn date_full(d: &glib::DateTime) -> String {
    let (wd, day, m, y) = (day_full(d.day_of_week()), d.day_of_month(), month_full(d.month()), d.year());
    match lang() {
        "nl" | "fr" => format!("{wd} {day} {m} {y}"),
        "de" => format!("{wd}, {day}. {m} {y}"),
        _ => format!("{wd}, {day} {m} {y}"),
    }
}

/// The phone's first day of the week (from its region: Sunday in the US, Saturday in much of the
/// Middle East, Monday elsewhere).
pub fn phone_first_day() -> i32 {
    let region = glib::language_names().iter().find_map(|n| n.split(['.', '@']).next().and_then(|l| l.split('_').nth(1)).map(|r| r.to_string())).unwrap_or_default();
    const SUNDAY: &[&str] = &["US", "CA", "MX", "BR", "JP", "KR", "TW", "HK", "IL", "PH", "ZA", "IN", "SA", "PE", "CO", "VE", "GT", "HN", "PA", "DO", "PR", "TH", "ID", "KE", "ZW", "AR"];
    const SATURDAY: &[&str] = &["AE", "AF", "BH", "DJ", "DZ", "EG", "IQ", "IR", "JO", "KW", "LY", "OM", "QA", "SD", "SY"];
    if SUNDAY.contains(&region.as_str()) {
        7
    } else if SATURDAY.contains(&region.as_str()) {
        6
    } else {
        1
    }
}

/// The seven ISO days starting on [first].
pub fn week_days(first: i32) -> Vec<i32> {
    (0..7).map(|i| (first - 1 + i).rem_euclid(7) + 1).collect()
}

/// "in 7 h 20 min" (rounded up to the minute).
pub fn until_text(ms: i64) -> String {
    let total_min = (ms.max(0) + 59_999) / 60_000;
    let (days, hours, minutes) = (total_min / 1440, (total_min / 60) % 24, total_min % 60);
    if days > 0 {
        f("in {d}d {h}h", &[("d", &days), ("h", &hours)])
    } else if hours > 0 {
        f("in {h}h {m}min", &[("h", &hours), ("m", &minutes)])
    } else {
        f("in {m} min", &[("m", &minutes)])
    }
}

/// 1:05:09, 4:32 or (with hundredths) 4:32.07.
pub fn format_ms(ms: i64, hundredths: bool) -> String {
    let total = ms.max(0);
    let s = total / 1000;
    let (h, m, sec) = (s / 3600, (s % 3600) / 60, s % 60);
    let base = if h > 0 { format!("{h}:{m:02}:{sec:02}") } else { format!("{m}:{sec:02}") };
    if hundredths { format!("{base}.{:02}", (total % 1000) / 10) } else { base }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats() {
        assert_eq!(format_ms(3_909_000, false), "1:05:09");
        assert_eq!(format_ms(272_070, true), "4:32.07");
        assert_eq!(week_days(7), vec![7, 1, 2, 3, 4, 5, 6]);
        assert_eq!(city_name("America/Argentina/Buenos_Aires"), "Buenos Aires");
    }
}
