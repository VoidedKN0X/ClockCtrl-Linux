// SPDX-License-Identifier: GPL-3.0-only
//! The few words at the login screen, in the phone's language, and the time.

use gtk::glib;

fn language() -> &'static str {
    glib::language_names().iter().find_map(|n| ["nl", "fr", "de", "en"].into_iter().find(|l| n.as_str() == *l || n.starts_with(&format!("{l}_")))).unwrap_or("en")
}

pub fn t(s: &'static str) -> &'static str {
    pick(language(), s)
}

fn pick(l: &str, s: &'static str) -> &'static str {
    match (l, s) {
        ("nl", "Alarm") => "Wekker",
        ("fr", "Alarm") => "Alarme",
        ("de", "Alarm") => "Wecker",
        ("fr", "Timer") => "Minuteur",
        ("nl", "Stop") => "Stoppen",
        ("fr", "Stop") => "Arrêter",
        ("de", "Stop") => "Stopp",
        ("nl", "Snooze") => "Snoozen",
        ("fr", "Snooze") => "Répéter",
        ("de", "Snooze") => "Schlummern",
        _ => s,
    }
}

/// "Snooze (10 min)"
pub fn snooze(minutes: i64) -> String {
    format!("{} ({minutes} min)", t("Snooze"))
}

/// The time now: "07:30", or "7:30 AM".
pub fn time(h24: bool) -> String {
    // (Read again each time: the time zone may be set while the login screen shows.)
    let zone = std::fs::read_link("/etc/localtime").ok().and_then(|p| p.to_str().and_then(|p| p.split_once("zoneinfo/")).map(|(_, z)| z.to_string())).and_then(|z| glib::TimeZone::from_identifier(Some(&z))).unwrap_or_else(glib::TimeZone::local);
    glib::DateTime::now(&zone).map(|d| written(d.hour(), d.minute(), h24, language())).unwrap_or_default()
}

fn written(h: i32, m: i32, h24: bool, l: &str) -> String {
    if h24 {
        return format!("{h:02}:{m:02}");
    }
    let half = match (l, h >= 12) {
        ("nl", false) => "a.m.",
        ("nl", true) => "p.m.",
        (_, false) => "AM",
        (_, true) => "PM",
    };
    format!("{}:{m:02} {half}", if h % 12 == 0 { 12 } else { h % 12 })
}

#[cfg(test)]
#[test]
fn the_time_as_the_phone_writes_it() {
    assert_eq!(written(7, 5, true, "nl"), "07:05");
    assert_eq!(written(0, 5, false, "en"), "12:05 AM");
    assert_eq!(written(19, 30, false, "nl"), "7:30 p.m.");
    for l in ["en", "nl", "fr", "de"] {
        for w in ["Alarm", "Timer", "Stop", "Snooze"] {
            assert!(!pick(l, w).is_empty());
        }
    }
}
