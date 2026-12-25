// SPDX-License-Identifier: GPL-3.0-only
//! Ctrl easter eggs (EasterEgg.kt): a small hidden surprise that plays over the window for a
//! moment and goes away by itself. It never changes any data.

use gtk::glib;
use gtk::prelude::*;

use crate::ui::window::Window;

/// The golden one (EggKind.Gold): a golden glow over the whole window with [text] in a small bubble
/// at the top that pops in; it all fades out after 2.2 s and is gone at 2.8 s.
pub fn fire(win: &Window, text: &str) {
    let layer = win.layer().clone();
    let glow = gtk::Box::builder().css_classes(["egg-gold"]).hexpand(true).vexpand(true).can_target(false).build();
    let bubble = gtk::Label::builder().label(text).css_classes(["egg-bubble", "pop"]).halign(gtk::Align::Center).valign(gtk::Align::Start).can_target(false).wrap(true).justify(gtk::Justification::Center).build();
    let shot = gtk::Overlay::builder().can_target(false).css_classes(["egg"]).build();
    shot.set_child(Some(&glow));
    shot.add_overlay(&bubble);
    layer.add_overlay(&shot);
    crate::app::feedback(crate::haptic::FIRM);
    glib::idle_add_local_once({
        let b = bubble.clone();
        move || b.remove_css_class("pop")
    });
    let s2 = shot.clone();
    glib::timeout_add_local_once(std::time::Duration::from_millis(2200), move || s2.add_css_class("fading"));
    glib::timeout_add_local_once(std::time::Duration::from_millis(2800), move || layer.remove_overlay(&shot));
}
