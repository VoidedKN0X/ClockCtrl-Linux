// SPDX-License-Identifier: GPL-3.0-only
//! Ctrl easter eggs (EasterEgg.kt): a small hidden surprise that plays over the window for a
//! moment and goes away by itself. It never changes any data.

use adw::prelude::*;
use gtk::glib;

use crate::ui::window::Window;

/// A golden glow over the window with [text] in a bubble at the top.
pub fn fire(win: &Window, text: &str) {
    let w = win.widget().clone();
    w.add_css_class("egg-gold");
    win.toast(text);
    crate::app::feedback("button-pressed");
    glib::timeout_add_local_once(std::time::Duration::from_millis(2800), move || w.remove_css_class("egg-gold"));
}
