// SPDX-License-Identifier: GPL-3.0-only
//! The application object, and short haptic feedback through feedbackd.

use std::cell::RefCell;

use gtk::prelude::*;
use gtk::{gio, glib};

thread_local! {
    static APP: RefCell<Option<adw::Application>> = const { RefCell::new(None) };
}

pub fn set(app: &adw::Application) {
    APP.with(|a| a.replace(Some(app.clone())));
}

pub fn get() -> Option<adw::Application> {
    APP.with(|a| a.borrow().clone())
}

/// A short feedbackd event (Android's haptic feedback). Does nothing without feedbackd.
pub fn feedback(event: &str) {
    let Ok(conn) = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE) else { return };
    let hints = glib::VariantDict::new(None).end();
    conn.call(Some("org.sigxcpu.Feedback"), "/org/sigxcpu/Feedback", "org.sigxcpu.Feedback", "TriggerFeedback", Some(&(crate::APP_ID, event, hints, -1i32).to_variant()), None, gio::DBusCallFlags::NONE, 1000, gio::Cancellable::NONE, |_| {});
}
