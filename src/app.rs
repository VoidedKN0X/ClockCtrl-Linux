// SPDX-License-Identifier: GPL-3.0-only
//! The application object, and short haptic feedback through feedbackd.

use std::cell::RefCell;


thread_local! {
    static APP: RefCell<Option<adw::Application>> = const { RefCell::new(None) };
}

pub fn set(app: &adw::Application) {
    APP.with(|a| a.replace(Some(app.clone())));
}

pub fn get() -> Option<adw::Application> {
    APP.with(|a| a.borrow().clone())
}

/// A short vibration (Android's haptic feedback; haptic.rs).
pub fn feedback(event: &'static str) {
    crate::haptic::haptic(crate::APP_ID, event);
}
