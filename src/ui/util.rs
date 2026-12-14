// SPDX-License-Identifier: GPL-3.0-only
//! Small helpers for the screens.

use gtk::glib;

/// Today's date as yyyy-mm-dd (file names).
pub fn today_iso() -> String {
    glib::DateTime::now_local().ok().and_then(|d| d.format("%Y-%m-%d").ok()).map(|s| s.to_string()).unwrap_or_default()
}

/// Now as ISO 8601 with the offset (the createdAt of export files).
pub fn now_iso() -> String {
    glib::DateTime::now_local().ok().and_then(|d| d.format_iso8601().ok()).map(|s| s.to_string()).unwrap_or_default()
}
