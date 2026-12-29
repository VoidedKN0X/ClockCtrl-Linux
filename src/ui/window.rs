// SPDX-License-Identifier: GPL-3.0-only
//! The window (MainActivity.kt, AppRoot.kt): navigation, toasts, the app lock and the tabs.

use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;
use gtk::glib;

use crate::data::lock;

/// Something to open once ClockCtrl is unlocked.
#[derive(Clone, Debug)]
pub enum Pending {
    Tab(&'static str),
    /// The alarm editor for a new alarm.
    NewAlarm,
    Toast(String),
}

#[derive(Clone)]
pub struct Window(Rc<Inner>);

struct Inner {
    win: adw::ApplicationWindow,
    nav: adw::NavigationView,
    toasts: adw::ToastOverlay,
    /// Over everything: the easter eggs play here.
    layer: gtk::Overlay,
    pending: RefCell<Vec<Pending>>,
    select_tab: RefCell<Option<Rc<dyn Fn(&str)>>>,
}

thread_local! {
    static CURRENT: RefCell<Option<Window>> = const { RefCell::new(None) };
}

impl Window {
    pub fn new(app: &adw::Application) -> Self {
        let nav = adw::NavigationView::new();
        let toasts = adw::ToastOverlay::new();
        toasts.set_child(Some(&nav));
        let layer = gtk::Overlay::new();
        layer.set_child(Some(&toasts));
        let win = adw::ApplicationWindow::builder().application(app).title("ClockCtrl").default_width(400).default_height(800).width_request(360).height_request(120).build();
        // As one of the lock's own: an alarm that already rings must not be hidden by a lock that comes later.
        crate::ui::cover::own(|| crate::ui::cover::install(&win, &layer));
        crate::ui::calm::dialogs(&win);
        crate::ui::inview::pages(&win);
        crate::ui::widgets::watch_press(&win);
        // Closed screens and dialogs are freed (release.rs).
        crate::ui::release::watch(&win, &nav);
        win.connect_close_request(|_| {
            lock::left_app();
            CURRENT.with(|c| c.replace(None));
            glib::Propagation::Proceed
        });
        win.connect_is_active_notify(|w| {
            if crate::test_env_os("CLOCKCTRL_DEBUG").is_some() {
                eprintln!("window active: {}", w.is_active());
            }
            let Some(me) = Window::current() else { return };
            if !w.is_active() {
                lock::left_app();
            } else {
                if lock::needs_unlock() {
                    me.show_lock();
                }
                crate::data::away::here();
            }
        });
        let this = Self(Rc::new(Inner { win, nav, toasts, layer, pending: RefCell::new(vec![]), select_tab: RefCell::new(None) }));
        CURRENT.with(|c| c.replace(Some(this.clone())));
        this
    }

    pub fn current() -> Option<Window> {
        CURRENT.with(|c| c.borrow().clone())
    }
    pub fn present(&self) {
        // Locked before it's on the screen again, not once it is.
        if lock::enabled() && lock::needs_unlock() {
            self.show_lock();
        }
        self.0.win.present();
    }
    pub fn widget(&self) -> &adw::ApplicationWindow {
        &self.0.win
    }
    pub fn layer(&self) -> &gtk::Overlay {
        &self.0.layer
    }
    pub fn nav(&self) -> &adw::NavigationView {
        &self.0.nav
    }
    pub fn push(&self, p: &adw::NavigationPage) {
        self.0.nav.push(p);
    }
    /// Messages sit above the floating tab bar while the tabs show, not on it.
    fn lift_toasts(&self) {
        if self.0.nav.visible_page().and_then(|p| p.tag()).is_some_and(|t| t == "home") {
            self.0.toasts.add_css_class("above-bar");
        } else {
            self.0.toasts.remove_css_class("above-bar");
        }
    }
    pub fn toast(&self, t: &str) {
        // A long text wraps instead of being cut off at the edge of the message.
        let toast = adw::Toast::new("");
        // Fewer characters a line when the text is large, or the message is measured wider than the screen,
        // too low for its lines, and the first and last line are cut off.
        let chars = (30.0 * 98304.0 / gtk::Settings::default().map_or(98304, |s| s.gtk_xft_dpi()).max(98304) as f64) as i32;
        let label = gtk::Label::builder().label(t).wrap(t.chars().count() as i32 > chars).wrap_mode(gtk::pango::WrapMode::WordChar).max_width_chars(chars).justify(gtk::Justification::Center).build();
        toast.set_custom_title(Some(&label));
        toast.set_timeout(4);
        self.lift_toasts();
        self.0.toasts.add_toast(toast);
    }
    pub fn set_select_tab(&self, f: Rc<dyn Fn(&str)>) {
        self.0.select_tab.replace(Some(f));
    }
    pub fn select_tab(&self, name: &str) {
        if let Some(h) = self.0.nav.find_page("home") {
            self.0.nav.pop_to_page(&h);
        }
        let f = self.0.select_tab.borrow().clone();
        if let Some(f) = f {
            f(name);
        }
    }

    pub fn start(&self) {
        if lock::needs_unlock() {
            lock::lock();
        }
        self.show_main();
        if lock::enabled() && lock::is_locked() {
            self.show_lock();
        }
        tell_unreadable(self.widget());
        let me = self.clone();
        crate::saved::on_failure(move || {
            let now = me.widget().is_visible() && !(lock::enabled() && !lock::is_open());
            if now {
                me.toast(crate::i18n::t("This couldn't be saved. Is this phone's storage full?"));
            }
            now
        });
        crate::saved::later();
    }

    pub fn show_main(&self) {
        self.0.select_tab.replace(None);
        self.0.nav.replace(&[crate::ui::home::page(self)]);
        self.run_pending();
    }

    pub fn show_lock(&self) {
        if crate::ui::cover::shown(&self.0.win) {
            return;
        }
        lock::lock();
        crate::ui::lock::lock_screen(self);
    }

    /// After unlocking.
    pub fn unlocked(&self) {
        self.run_pending();
    }

    pub fn open(&self, p: Pending) {
        self.0.pending.borrow_mut().push(p);
        self.run_pending();
    }

    fn run_pending(&self) {
        if lock::enabled() && lock::is_locked() {
            return;
        }
        let list = std::mem::take(&mut *self.0.pending.borrow_mut());
        for p in list {
            match p {
                Pending::Tab(t) => self.select_tab(t),
                Pending::NewAlarm => {
                    self.select_tab("alarms");
                    crate::ui::alarms::open_editor(self, None);
                }
                Pending::Toast(t) => self.toast(&t),
            }
        }
    }
}

/// Says once what of the app's own files couldn't be read.
pub fn tell_unreadable(win: &impl IsA<gtk::Widget>) {
    // Behind the app lock the note stays where it is: unlocking calls this again.
    if win.as_ref().downcast_ref::<adw::ApplicationWindow>().is_some_and(crate::ui::cover::shown) {
        return;
    }
    crate::ui::unreadable::tell(win, &[
        (crate::data::store::file(), crate::i18n::t("Alarms, timers and cities: some may be missing or changed. Check them.")),
        (crate::data::settings::path(), crate::i18n::t("Settings: some are back to what they were at the start. Check them.")),
        (crate::data::lock::lost_file(), crate::i18n::t("App lock: what it saved was damaged, so the lock is off now. Set a PIN again.")),
    ]);
}
