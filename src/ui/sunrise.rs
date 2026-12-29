// SPDX-License-Identifier: GPL-3.0-only
//! The sunrise before an alarm (SunriseActivity.kt): a full-screen page that slowly turns from a
//! deep warm colour to bright white while the screen brightens. Silent; the alarm rings at its
//! time. Never behind the app lock. "I'm awake" skips this alarm (after the sum, if it has one).

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use adw::prelude::*;
use gtk::glib;

use crate::data::paths::now_ms;
use crate::data::{store, sunrise, tz};
use crate::i18n::{f, t};
use crate::svc::{ops, ring, system};
use crate::ui::widgets::*;

/// The page closes this long after the ring if the ring never came.
const LINGER_MS: i64 = 90_000;

thread_local! {
    static WINDOW: RefCell<Option<(i32, adw::ApplicationWindow)>> = const { RefCell::new(None) };
}

/// Opens the sunrise page for alarm [id] (start → ring). [take_over]: the screen brightness
/// follows the sunrise (the phone isn't in use).
pub fn open(id: i32, start: i64, ring_at: i64, take_over: bool) {
    let Some(app) = crate::app::get() else { return };
    if let Some((_, w)) = WINDOW.with(|w| w.borrow_mut().take()) {
        w.close();
    }
    // It shows over the app lock too.
    let w = crate::ui::cover::own(|| adw::ApplicationWindow::builder().application(&app).title(t("Sunrise alarm")).default_width(400).default_height(800).build());
    crate::ui::calm::dialogs(&w);
    crate::ui::inview::pages(&w);
    w.add_css_class("sunrise-window");
    let css = gtk::CssProvider::new();
    gtk::style_context_add_provider_for_display(&WidgetExt::display(&w), &css, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION + 10);
    let solving = Rc::new(Cell::new(false));
    let alarm = store::get().alarm(id).cloned();
    let challenge = alarm.as_ref().map(|a| a.challenge).unwrap_or(0);
    let label = alarm.as_ref().map(|a| a.label.clone()).filter(|l| !l.is_empty()).unwrap_or_else(|| t("Sunrise alarm").to_string());

    // Kept awake and on while it shows (FLAG_KEEP_SCREEN_ON).
    let awake = Rc::new(RefCell::new(system::inhibit(true, "Sunrise alarm")));
    let cookie = app.inhibit(Some(&w), gtk::ApplicationInhibitFlags::IDLE | gtk::ApplicationInhibitFlags::SUSPEND, Some("Sunrise alarm"));
    let before = if take_over { system::brightness() } else { None };

    let awake_now: Rc<dyn Fn()> = {
        let w = w.clone();
        Rc::new(move || {
            // Skips the ring this sunrise leads to (a one-time alarm switches off).
            ops::skip_next(id);
            w.close();
        })
    };
    let page = vbox(0);
    page.add_css_class("sunrise-page");
    let build: Rc<dyn Fn()> = {
        let (w, page, solving, awake_now) = (w.clone(), page.clone(), solving.clone(), awake_now.clone());
        Rc::new(move || {
            if solving.get() && challenge > 0 {
                let col = vbox(10);
                col.add_css_class("ring-page");
                crate::ui::ringing::tight(&col);
                col.set_margin_start(20);
                col.set_margin_end(20);
                col.set_margin_top(16);
                let head = vbox(0);
                head.append(&gtk::Label::builder().label(f("Solve the sum to skip the alarm at {time}", &[("time", &tz::time_text(ring_at))])).wrap(true).justify(gtk::Justification::Center).css_classes(["title-4"]).build());
                col.append(&head);
                col.append(&crate::ui::ringing::challenge_panel(challenge, awake_now.clone()));
                let s2 = solving.clone();
                let w2 = w.clone();
                let back = gtk::Button::builder().label(t("Back")).css_classes(["ring-button", "plain"]).margin_top(16).build();
                back.connect_clicked(move |_| {
                    s2.set(false);
                    if let Some(c) = w2.content() {
                        c.activate_action("sunrise.rebuild", None).ok();
                    }
                });
                col.append(&back);
                let page = adw::Clamp::builder().maximum_size(480).child(&col).build();
                crate::ui::ringing::sideways(&page, &col, &head, None);
                w.set_content(Some(&scrolled(&page)));
                return;
            }
            w.set_content(Some(&page));
        })
    };
    let col = vbox(0);
    col.set_margin_start(20);
    col.set_margin_end(20);
    col.set_margin_top(32);
    col.set_margin_bottom(32);
    col.set_vexpand(true);
    let (what, todo) = (vbox(0), vbox(0));
    what.set_vexpand(true);
    let top = gtk::Box::builder().vexpand(true).build();
    what.append(&top);
    let sun = icon("daytime-sunrise-symbolic", 40, &["sun-fg"]);
    what.append(&sun);
    let time = gtk::Label::builder().css_classes(["hero-num", "ring-time", "sun-fg"]).margin_top(20).build();
    fit_time(&time, 40);
    what.append(&time);
    what.append(&gtk::Label::builder().label(&label).css_classes(["title-2", "sun-fg"]).wrap(true).wrap_mode(gtk::pango::WrapMode::WordChar).lines(3).ellipsize(gtk::pango::EllipsizeMode::End).justify(gtk::Justification::Center).margin_top(8).build());
    what.append(&gtk::Label::builder().label(f("Alarm at {time}", &[("time", &tz::time_text(ring_at))])).css_classes(["mono", "sun-fg"]).margin_top(6).build());
    col.append(&what);
    let gap = gtk::Box::builder().vexpand(true).build();
    gap.set_size_request(-1, 40);
    col.append(&gap);
    let awake_b = gtk::Button::builder().label(t("I'm awake")).css_classes(["sun-button"]).build();
    {
        let (solving, build, awake_now) = (solving.clone(), build.clone(), awake_now.clone());
        awake_b.connect_clicked(move |_| {
            if challenge > 0 {
                solving.set(true);
                build();
            } else {
                awake_now();
            }
        });
    }
    todo.append(&adw::Clamp::builder().maximum_size(480).child(&awake_b).build());
    todo.append(&gtk::Label::builder().label(if challenge > 0 { t("Solve a sum to skip this alarm. A repeating alarm rings as usual next time.") } else { t("Skips this alarm. A repeating alarm rings as usual next time.") }).css_classes(["caption", "sun-fg"]).wrap(true).justify(gtk::Justification::Center).margin_top(8).build());
    col.append(&todo);
    {
        let (what, todo, top, time, gap) = (what.clone(), todo.clone(), top.clone(), time.clone(), gap.clone());
        on_turn(&col, move |col, low| {
            crate::ui::ringing::columns(col, &what, &gap, &todo, low);
            top.set_visible(!low);
            sun.set_visible(!(low && crate::ui::ringing::large()));
            crate::ui::ringing::half(&time, low);
        });
    }
    page.append(&col);
    {
        // "Back" from the sum.
        let group = gtk::gio::SimpleActionGroup::new();
        let act = gtk::gio::SimpleAction::new("rebuild", None);
        let b2 = build.clone();
        act.connect_activate(move |_, _| b2());
        group.add_action(&act);
        w.insert_action_group("sunrise", Some(&group));
    }
    build();

    let last_b = Rc::new(Cell::new(-1.0f64));
    let tick = {
        let (w, css, time, last_b) = (w.clone(), css.clone(), time.clone(), last_b.clone());
        move || -> bool {
            let now = now_ms();
            let p = sunrise::progress(now, start, ring_at);
            let bg = sunrise::color_at(p);
            let fg = if sunrise::dark_text(p) { "rgba(42,26,16,1)".to_string() } else { format!("rgba(255,230,204,{:.2})", 0.55 + 0.35 * p) };
            css.load_from_string(&format!(".sunrise-window, .sunrise-page {{ background: #{bg:06X}; }} .sunrise-page .sun-fg {{ color: {fg}; }} .sunrise-page .sun-button {{ color: {fg}; background: alpha(currentColor, 0.16); border: 1px solid alpha(currentColor, 0.4); border-radius: 30px; min-height: 64px; font-weight: 600; }}"));
            time.set_label(&tz::time_text(now));
            if take_over {
                let b = sunrise::brightness(p);
                if (b - last_b.get()).abs() >= 0.004 {
                    last_b.set(b);
                    system::set_brightness(b);
                }
            }
            // The alarm rings: the ringing window takes over.
            if ring::current().is_some_and(|r| !r.is_timer && r.id == id) {
                w.close();
                return false;
            }
            // Switched off, skipped, changed or deleted; or the ring never came.
            if (now < ring_at && !crate::svc::sunrise::still_due(id, ring_at, now)) || now > ring_at + LINGER_MS {
                w.close();
                return false;
            }
            true
        }
    };
    tick();
    let weak = w.downgrade();
    glib::timeout_add_local(std::time::Duration::from_millis(500), move || {
        if weak.upgrade().is_none() || !tick() {
            return glib::ControlFlow::Break;
        }
        glib::ControlFlow::Continue
    });
    {
        let app2 = app.clone();
        w.connect_close_request(move |w| {
            WINDOW.with(|x| {
                if x.borrow().as_ref().is_some_and(|(_, xw)| xw == w) {
                    x.replace(None);
                }
            });
            gtk::style_context_remove_provider_for_display(&WidgetExt::display(w), &css);
            app2.uninhibit(cookie);
            awake.replace(None);
            if let Some(b) = before {
                system::set_brightness(b);
            }
            glib::Propagation::Proceed
        });
    }
    WINDOW.with(|x| x.replace(Some((id, w.clone()))));
    w.fullscreen();
    w.present();
}

/// Tapping the sunrise notification: the page for that alarm.
pub fn show(id: i32) {
    if let Some((wid, w)) = WINDOW.with(|w| w.borrow().clone()) {
        if wid == id {
            w.present();
            return;
        }
    }
    if let Some((start, ring_at)) = crate::svc::sunrise::showing(id) {
        open(id, start, ring_at, false);
    }
}
