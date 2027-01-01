// SPDX-License-Identifier: GPL-3.0-only
//! The notification at the login screen: urgent, so the screen turns on, without a sound or vibration of its own. It has
//! the panel's buttons, for a login screen where the panel can't be shown.

use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;

use gtk::prelude::*;
use gtk::{gio, glib};

use crate::panel::Press;

pub const NAME: &str = "org.freedesktop.Notifications";
const PATH: &str = "/org/freedesktop/Notifications";

struct Inner {
    bus: gio::DBusConnection,
    id: Cell<u32>,
    ended: Cell<bool>,
}

/// Shown until it's dropped.
pub struct Note {
    inner: Rc<Inner>,
    _pressed: gio::SignalSubscription,
}

impl Note {
    pub fn show(title: &str, body: &str, snooze: Option<&str>, stop: Option<&str>, pressed: fn(Press)) -> Option<Note> {
        let bus = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE).ok()?;
        let inner = Rc::new(Inner { bus: bus.clone(), id: Cell::new(0), ended: Cell::new(false) });
        let i = Rc::downgrade(&inner);
        let sub = bus.subscribe_to_signal(Some(NAME), Some(NAME), Some("ActionInvoked"), Some(PATH), None, gio::DBusSignalFlags::NONE, move |s| {
            let Some((id, what)) = s.parameters.get::<(u32, String)>() else { return };
            if i.upgrade().is_some_and(|i| i.id.get() == id && id != 0) {
                match what.as_str() {
                    "snooze" => pressed(Press::Snooze),
                    "stop" => pressed(Press::Stop),
                    _ => {}
                }
            }
        });
        let mut actions: Vec<&str> = vec![];
        for (id, name) in [("snooze", snooze), ("stop", stop)] {
            if let Some(n) = name {
                actions.extend([id, n]);
            }
        }
        let hints: HashMap<&str, glib::Variant> = HashMap::from([
            ("urgency", 2u8.to_variant()),
            ("category", "x-gnome.alarm".to_variant()),
            // phosh: no sound, no vibration, no light for this one. (Not with "suppress-sound": that makes it "quiet" again.)
            ("x-phosh-fb-profile", "none".to_variant()),
            ("transient", true.to_variant()),
        ]);
        let args = ("ClockCtrl", 0u32, "alarm-symbolic", title, body, actions, hints, 0i32).to_variant();
        let i = inner.clone();
        bus.call(Some(NAME), PATH, NAME, "Notify", Some(&args), None, gio::DBusCallFlags::NONE, 5000, gio::Cancellable::NONE, move |r| match r.map(|v| v.get::<(u32,)>()) {
            Ok(Some((id,))) if i.ended.get() => close(&i.bus, id),
            Ok(Some((id,))) => i.id.set(id),
            Ok(None) => {}
            Err(e) => eprintln!("clockctrl-login: no notification: {}", e.message()),
        });
        Some(Note { inner, _pressed: sub })
    }
}

fn close(bus: &gio::DBusConnection, id: u32) {
    bus.call(Some(NAME), PATH, NAME, "CloseNotification", Some(&(id,).to_variant()), None, gio::DBusCallFlags::NONE, 2000, gio::Cancellable::NONE, |_| {});
}

impl Drop for Note {
    fn drop(&mut self) {
        self.inner.ended.set(true);
        let id = self.inner.id.replace(0);
        if id != 0 {
            close(&self.inner.bus, id);
        }
    }
}

const SESSION: &str = "org.gnome.SessionManager";
const SESSION_PATH: &str = "/org/gnome/SessionManager";

/// The login screen doesn't go dark of itself while this is held. (The session manager also lets go of it when this program
/// is gone.)
pub struct ScreenOn(Rc<Inner>);

impl ScreenOn {
    pub fn hold() -> Option<ScreenOn> {
        const IDLE: u32 = 8;
        let bus = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE).ok()?;
        let inner = Rc::new(Inner { bus: bus.clone(), id: Cell::new(0), ended: Cell::new(false) });
        let i = inner.clone();
        let args = (crate::APP_ID, 0u32, "An alarm or timer is ringing", IDLE).to_variant();
        bus.call(Some(SESSION), SESSION_PATH, SESSION, "Inhibit", Some(&args), None, gio::DBusCallFlags::NO_AUTO_START, 5000, gio::Cancellable::NONE, move |r| match r.map(|v| v.get::<(u32,)>()) {
            Ok(Some((id,))) if i.ended.get() => let_go(&i.bus, id),
            Ok(Some((id,))) => i.id.set(id),
            Ok(None) => {}
            Err(e) => eprintln!("clockctrl-login: the screen may go dark: {}", e.message()),
        });
        Some(ScreenOn(inner))
    }
}

fn let_go(bus: &gio::DBusConnection, id: u32) {
    bus.call(Some(SESSION), SESSION_PATH, SESSION, "Uninhibit", Some(&(id,).to_variant()), None, gio::DBusCallFlags::NO_AUTO_START, 2000, gio::Cancellable::NONE, |_| {});
}

impl Drop for ScreenOn {
    fn drop(&mut self) {
        self.0.ended.set(true);
        let id = self.0.id.replace(0);
        if id != 0 {
            let_go(&self.0.bus, id);
        }
    }
}
