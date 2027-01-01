// SPDX-License-Identifier: GPL-3.0-only
//! The Alarms tab (AlarmsScreen.kt) and the alarm editor (AlarmEditScreen.kt).

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use adw::prelude::*;
use gtk::{gio, glib};

use crate::data::challenge;
use crate::data::model::Alarm;
use crate::data::paths::now_ms;
use crate::data::{settings, store, sunrise, tz};
use crate::events::{self, Event};
use crate::i18n::{f, t};
use crate::svc::{ops, sound, wake};
use crate::ui::widgets::*;
use crate::ui::window::Window;

pub fn view(win: &Window) -> gtk::Widget {
    let root = vbox(0);
    let sub = gtk::Label::builder().xalign(0.0).wrap(true).css_classes(["ctrl-label"]).build();
    let w = win.clone();
    let add = square_button("list-add-symbolic", t("Add alarm"), move || open_editor(&w, None));
    root.append(&crate::ui::home::tab_title(win, t("Alarms"), Some(&sub), Some(add.upcast_ref())));
    let warnings = vbox(6);
    warnings.set_margin_start(20);
    warnings.set_margin_end(20);
    let list = vbox(10);
    list.set_margin_start(20);
    list.set_margin_end(20);
    list.set_margin_top(6);
    list.set_margin_bottom(24);
    // (The warnings scroll with the alarms: in large text on the phone's side they would leave no room for them.)
    let body = vbox(0);
    body.append(&warnings);
    body.append(&list);
    let sc = scrolled(&body);
    sc.add_css_class("tab-content");
    root.append(&sc);

    let fill: Rc<dyn Fn()> = {
        let (w, list, sub, warnings) = (win.clone(), list.clone(), sub.clone(), warnings.clone());
        Rc::new(move || {
            let d = store::get();
            let now = now_ms();
            match d.next_alarm(now) {
                Some((_, at)) => {
                    sub.set_label(&f("Next alarm {when}", &[("when", &tz::until_text(at - now))]).to_uppercase());
                    sub.set_visible(true);
                }
                None => sub.set_visible(false),
            }
            clear(&warnings);
            fill_warnings(&w, &warnings);
            clear(&list);
            if d.alarms.is_empty() {
                let w2 = w.clone();
                list.append(&message_view("clockctrl-alarm-add-symbolic", t("No alarms"), Some(t("Add an alarm to wake up or be reminded at a set time. Alarms ring even in Do Not Disturb.")), Some((t("Add alarm"), Box::new(move || open_editor(&w2, None))))));
                return;
            }
            let first = settings::load().week_start.first_day();
            for a in &d.alarms {
                list.append(&card(&w, a, first, now));
            }
        })
    };
    let fill = gently(fill);
    fill();
    for e in [Event::Clock, Event::Settings] {
        let f2 = fill.clone();
        events::on(e, &root, move || f2());
    }
    // "in 7 h 20 min" keeps up.
    let weak = root.downgrade();
    let f2 = fill.clone();
    glib::timeout_add_seconds_local(30, move || {
        if weak.upgrade().is_none() {
            return glib::ControlFlow::Break;
        }
        f2();
        glib::ControlFlow::Continue
    });
    root.upcast()
}

fn card(win: &Window, a: &Alarm, first_day: i32, now: i64) -> gtk::Widget {
    let on = a.enabled;
    let c = vbox(12);
    c.add_css_class("alarm-card");
    if !on {
        c.add_css_class("off");
    }
    let top = hbox(12);
    let left = vbox(2);
    left.set_hexpand(true);
    let (time, ampm) = tz::clock_parts(a.hour, a.minute);
    let tl = hbox(6);
    let big = gtk::Label::builder().label(&time).css_classes(["readout", "alarm-time"]).xalign(0.0).build();
    tl.append(&big);
    // (What stands beside the time: the page's and the card's edges, the switch with its space, AM or PM.)
    let mut beside = 148;
    if let Some(ap) = ampm {
        let l = gtk::Label::builder().label(ap).css_classes(["label-strong"]).valign(gtk::Align::End).margin_bottom(6).build();
        beside += 6 + l.measure(gtk::Orientation::Horizontal, -1).1;
        tl.append(&l);
    }
    fit_time(&big, beside);
    left.append(&tl);
    let mut parts: Vec<String> = vec![];
    if !a.label.is_empty() {
        // (A very long name ends in "…", so what follows it stays in sight; the alarm's own page has all of it.)
        let short: String = a.label.chars().take(60).collect();
        parts.push(if short.len() < a.label.len() { format!("{}…", short.trim_end()) } else { short });
    }
    if on {
        if let Some(n) = a.next(now) {
            parts.push(tz::until_text(n - now));
        }
        if a.skip_until > now {
            parts.push(t("Skipping next").into());
        }
    }
    if a.sunrise_minutes > 0 {
        parts.push(t("Sunrise").into());
    }
    if a.challenge > 0 {
        parts.push(t("Sum to dismiss").into());
    }
    if !parts.is_empty() {
        left.append(&gtk::Label::builder().label(parts.join(" · ")).xalign(0.0).wrap(true).wrap_mode(gtk::pango::WrapMode::WordChar).css_classes(["dim-label", "caption"]).build());
    }
    top.append(&left);
    let sw = gtk::Switch::builder().active(on).valign(gtk::Align::Center).build();
    sw.update_property(&[gtk::accessible::Property::Label(&tz::clock_text(a.hour, a.minute))]);
    let a2 = a.clone();
    sw.connect_state_set(move |_, state| {
        // A light tick, like the system switches (islandToggle).
        crate::app::feedback(if state { crate::haptic::ON } else { crate::haptic::OFF });
        let x = a2.clone();
        let date = if state { x.date.clone() } else { None };
        ops::save_alarm(Alarm { enabled: state, skip_until: 0, date, ..x });
        glib::Propagation::Proceed
    });
    top.append(&sw);
    c.append(&top);
    let days = hbox(6);
    for d in tz::week_days(first_day) {
        let active = a.days.contains(&d);
        let chip = gtk::Label::builder().label(tz::day_narrow(d)).css_classes(["day-dot"]).build();
        if active {
            chip.add_css_class(if on { "on" } else { "set" });
        }
        days.append(&chip);
    }
    if a.days.is_empty() {
        // Wraps in what's left of the row (like Compose's Text), so "Une fois" never widens the card;
        // inside a word too when one doesn't fit ("Eenmalig" made the list 2 px wider than the phone).
        days.append(&gtk::Label::builder().label(t("Once")).css_classes(["mono", "dim-label"]).margin_start(4).wrap(true).wrap_mode(gtk::pango::WrapMode::WordChar).natural_wrap_mode(gtk::NaturalWrapMode::Word).hexpand(true).xalign(0.0).build());
    }
    c.append(&days);
    let click = gtk::GestureClick::new();
    let (w, id) = (win.clone(), a.id);
    click.connect_released(move |g, _, _, _| {
        g.set_state(gtk::EventSequenceState::Claimed);
        open_editor(&w, Some(id));
    });
    c.add_controller(click);
    c.upcast()
}

/// Alarms and timers whose last change isn't on the disk: they ring, but only while ClockCtrl keeps running.
pub fn unsaved_card(b: &gtk::Box) {
    if store::unsaved() {
        b.append(&warning_card(t("Your last changes to alarms and timers aren't saved. They work while ClockCtrl keeps running and are lost when it stops or the phone restarts. Is this phone's storage full? Tap to try again."), "dialog-warning-symbolic", || {
            store::save_again();
        }));
    }
}

/// What would stop an alarm from showing or ringing, with a way to fix it.
fn fill_warnings(win: &Window, b: &gtk::Box) {
    unsaved_card(b);
    if crate::data::paths::test_dir().is_none() && !wake::helper_installed() {
        let w = win.clone();
        b.append(&warning_card(t("ClockCtrl can't wake the phone from sleep yet, so alarms only ring while it's awake. Tap to see how to set it up."), "dialog-warning-symbolic", move || {
            let d = adw::AlertDialog::new(Some(t("Wake the phone for alarms")), Some(if wake::packaged() { t("Only the system may set the phone's wake-up clock. Switch on ClockCtrl's small wake helper once: run \"sudo systemctl enable --now clockctrl-wake@$USER.path\". It only reads the time of your next alarm and wakes the phone then; ClockCtrl itself keeps running as you.") } else { t("Only the system may set the phone's wake-up clock. Install ClockCtrl's small wake helper once: in the ClockCtrl folder you downloaded, run \"sudo sh install.sh\". It only reads the time of your next alarm and wakes the phone then; ClockCtrl itself keeps running as you.") }));
            d.add_response("ok", t("OK"));
            d.present(Some(w.widget()));
        }));
    }
    if let Some(s) = notification_settings() {
        if !s.boolean("enable") || !s.boolean("show-in-lock-screen") {
            b.append(&warning_card(t("Notifications are off for ClockCtrl, so alarms can't show when they ring. Tap to turn them on."), "notifications-disabled-symbolic", move || {
                let _ = s.set_boolean("enable", true);
                let _ = s.set_boolean("show-in-lock-screen", true);
                events::emit(Event::Clock);
            }));
        }
    }
}

/// Phosh's (GNOME's) notification switches for ClockCtrl.
fn notification_settings() -> Option<gio::Settings> {
    let src = gio::SettingsSchemaSource::default()?;
    let schema = src.lookup("org.gnome.desktop.notifications.application", true)?;
    if !schema.has_key("show-in-lock-screen") {
        return None;
    }
    let path = format!("/org/gnome/desktop/notifications/application/{}/", crate::APP_ID.to_lowercase().replace('.', "-"));
    Some(gio::Settings::with_path("org.gnome.desktop.notifications.application", &path))
}

// ---------- Sounds ----------

/// The name of a sound: None is the default alarm sound, "" is silent.
pub fn ringtone_name(r: Option<&str>) -> String {
    match r {
        None => t("Default alarm sound").into(),
        Some("") => t("Silent").into(),
        Some(p) => {
            let path = std::path::Path::new(p);
            if path.is_file() { sound::pretty(&path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default()) } else { t("Custom sound").into() }
        }
    }
}

/// The sound picker: the default sound, silent, the phone's sounds and a file of your own.
/// Tapping one plays a moment of it.
pub fn sound_sheet(parent: &impl IsA<gtk::Widget>, current: Option<String>, on: impl Fn(Option<String>) + 'static) {
    let on = Rc::new(on);
    let picked = Rc::new(RefCell::new(current.clone()));
    let d = adw::Dialog::builder().content_width(480).title(t("Sound")).build();
    let tv = adw::ToolbarView::new();
    let hb = adw::HeaderBar::new();
    let done = gtk::Button::builder().label(t("Save")).css_classes(["suggested-action"]).build();
    hb.pack_end(&done);
    tv.add_top_bar(&hb);
    let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).css_classes(["boxed-list"]).margin_start(12).margin_end(12).margin_bottom(16).build();
    let mut options: Vec<(Option<String>, String)> = vec![(None, t("Default alarm sound").into()), (Some(String::new()), t("Silent").into())];
    for (p, n) in sound::sounds() {
        if p != sound::DEFAULT_SOUND {
            options.push((Some(p), n));
        }
    }
    if let Some(c) = current.as_ref().filter(|c| !c.is_empty() && !options.iter().any(|(o, _)| o.as_ref() == Some(*c))) {
        options.push((Some(c.clone()), ringtone_name(Some(c))));
    }
    let checks: Rc<RefCell<Vec<(Option<String>, gtk::Image)>>> = Rc::new(RefCell::new(vec![]));
    let preview_ok = || crate::svc::ring::current().is_none();
    for (v, name) in options {
        let r = adw::ActionRow::builder().title(glib::markup_escape_text(&name)).activatable(true).build();
        let check = gtk::Image::from_icon_name("object-select-symbolic");
        check.set_visible(v == current);
        r.add_suffix(&check);
        checks.borrow_mut().push((v.clone(), check));
        let (picked, checks) = (picked.clone(), checks.clone());
        r.connect_activated(move |_| {
            picked.replace(v.clone());
            for (o, c) in checks.borrow().iter() {
                c.set_visible(*o == v);
            }
            if preview_ok() {
                sound::play(v.as_deref(), 0, None, || {});
                glib::timeout_add_seconds_local_once(4, || {
                    if crate::svc::ring::current().is_none() {
                        sound::stop();
                    }
                });
            }
        });
        list.append(&r);
    }
    // A sound file of your own.
    let own = adw::ActionRow::builder().title(glib::markup_escape_text(t("Choose a file…"))).activatable(true).build();
    own.add_prefix(&gtk::Image::from_icon_name("folder-music-symbolic"));
    {
        let (d2, on) = (d.clone(), on.clone());
        own.connect_activated(move |row| {
            crate::data::lock::expect_return();
            let filter = gtk::FileFilter::new();
            filter.add_mime_type("audio/*");
            filter.set_name(Some(t("Sound")));
            let filters = gio::ListStore::new::<gtk::FileFilter>();
            filters.append(&filter);
            let fd = gtk::FileDialog::builder().modal(true).filters(&filters).build();
            let (d3, on) = (d2.clone(), on.clone());
            let parent = row.root().and_downcast::<gtk::Window>();
            fd.open(parent.as_ref(), gio::Cancellable::NONE, move |res| {
                if let Some(p) = res.ok().and_then(|f| f.path()) {
                    on(Some(p.to_string_lossy().to_string()));
                    d3.close();
                }
            });
        });
    }
    list.append(&own);
    let sc = gtk::ScrolledWindow::builder().hscrollbar_policy(gtk::PolicyType::Never).propagate_natural_height(true).max_content_height(560).child(&list).build();
    tv.set_content(Some(&sc));
    d.set_child(Some(&tv));
    {
        let (d2, picked, on) = (d.clone(), picked.clone(), on.clone());
        done.connect_clicked(move |_| {
            on(picked.borrow().clone());
            d2.close();
        });
    }
    d.connect_closed(|_| {
        if crate::svc::ring::current().is_none() {
            sound::stop();
        }
    });
    d.present(Some(parent));
}

// ---------- The editor ----------

/// The hour or the minute. Beside it: what was typed there when that isn't one ("71", or nothing). GTK makes the nearest
/// number of it as soon as something else is tapped, so Save has to know.
fn spin(lo: f64, hi: f64, value: f64) -> (gtk::SpinButton, Rc<RefCell<Option<String>>>) {
    let wrong = Rc::new(RefCell::new(None::<String>));
    let ours = Rc::new(Cell::new(false));
    let s = gtk::SpinButton::with_range(lo, hi, 1.0);
    s.set_orientation(gtk::Orientation::Vertical);
    s.set_wrap(true);
    s.set_numeric(true);
    s.add_css_class("time-spin");
    super::passing::by(&s);
    {
        let ours = ours.clone();
        s.connect_output(move |s| {
            ours.set(true);
            s.set_text(&format!("{:02}", s.value() as i32));
            ours.set(false);
            glib::Propagation::Stop
        });
    }
    s.set_value(value);
    {
        let wrong = wrong.clone();
        s.connect_changed(move |s| {
            if !ours.get() {
                let typed = s.text().to_string();
                let good = typed.parse::<f64>().is_ok_and(|n| (lo..=hi).contains(&n));
                s.remove_css_class("wrong");
                wrong.replace((!good).then_some(typed));
            }
        });
    }
    {
        // "+" and "-" make a new number of it; the nearest one that GTK takes first doesn't count.
        let wrong = wrong.clone();
        s.connect_value_changed(move |s| {
            let nearest = wrong.borrow().as_ref().map(|typed| typed.parse::<f64>().unwrap_or(0.0).clamp(lo, hi));
            if nearest.is_some_and(|n| n != s.value()) {
                s.remove_css_class("wrong");
                wrong.replace(None);
            }
        });
    }
    // Two digits at most: a third one begins a new number. (Three of them didn't fit in the field, and "12" with a 1 typed
    // after it isn't an hour.)
    if let Some(text) = s.delegate().and_downcast::<gtk::Text>() {
        text.connect_insert_text(|text, new, at| {
            if text.text_length() > 0 && usize::from(text.text_length()) + new.chars().count() > 2 && new.chars().all(|c| c.is_ascii_digit()) {
                text.stop_signal_emission_by_name("insert-text");
                text.delete_text(0, -1);
                *at = 0;
                let last: String = new.chars().rev().take(2).collect::<Vec<_>>().into_iter().rev().collect();
                text.insert_text(&last, at);
            }
        });
    }
    (s, wrong)
}

/// Adding (None) or changing an alarm.
pub fn open_editor(win: &Window, id: Option<i32>) {
    let original = id.and_then(|i| store::get().alarm(i).cloned());
    let start = original.clone().unwrap_or_else(|| {
        let next_hour = tz::local_at(now_ms() + 3_600_000);
        Alarm { id: -1, hour: next_hour.hour(), minute: 0, ..Default::default() }
    });
    let h24 = tz::is_24h();
    let col = column();

    // The time.
    let time_row = hbox(8);
    time_row.set_halign(gtk::Align::Center);
    time_row.add_css_class("time-picker");
    let shown_hour = if h24 { start.hour } else if start.hour % 12 == 0 { 12 } else { start.hour % 12 };
    let (hs, wrong_hour) = if h24 { spin(0.0, 23.0, shown_hour as f64) } else { spin(1.0, 12.0, shown_hour as f64) };
    let (ms, wrong_minute) = spin(0.0, 59.0, start.minute as f64);
    time_row.append(&hs);
    time_row.append(&gtk::Label::builder().label(":").css_classes(["time-colon"]).build());
    time_row.append(&ms);
    let pm = Rc::new(Cell::new(start.hour >= 12));
    if !h24 {
        let ap = vbox(6);
        ap.set_valign(gtk::Align::Center);
        let am_b = gtk::ToggleButton::builder().label(tz::clock_parts(1, 0).1.unwrap_or("AM")).css_classes(["choice-chip"]).active(!pm.get()).build();
        let pm_b = gtk::ToggleButton::builder().label(tz::clock_parts(13, 0).1.unwrap_or("PM")).css_classes(["choice-chip"]).group(&am_b).active(pm.get()).build();
        let p2 = pm.clone();
        pm_b.connect_toggled(move |b| p2.set(b.is_active()));
        ap.append(&am_b);
        ap.append(&pm_b);
        time_row.append(&ap);
    }
    col.append(&time_row);
    let hour = {
        let (hs, pm) = (hs.clone(), pm.clone());
        move || {
            let v = hs.value() as i32;
            if h24 { v } else { (v % 12) + if pm.get() { 12 } else { 0 } }
        }
    };

    // Repeat.
    let days = Rc::new(RefCell::new(start.days.clone()));
    let rep = vbox(8);
    let head = ctrl_label(t("Repeat"));
    // (As far in as the headings of the groups below.)
    head.set_margin_start(12);
    rep.append(&head);
    let dr = gtk::Box::builder().orientation(gtk::Orientation::Horizontal).spacing(6).homogeneous(true).build();
    for d in tz::week_days(settings::load().week_start.first_day()) {
        let b = gtk::ToggleButton::builder().label(tz::day_narrow(d)).css_classes(["day-toggle"]).active(start.days.contains(&d)).tooltip_text(tz::day_short(d)).build();
        b.update_property(&[gtk::accessible::Property::Label(tz::day_short(d))]);
        let days = days.clone();
        b.connect_toggled(move |b| {
            let mut v = days.borrow_mut();
            v.retain(|x| *x != d);
            if b.is_active() {
                v.push(d);
            }
            v.sort();
        });
        dr.append(&b);
    }
    rep.append(&dr);
    col.append(&rep);

    // Label, sound, vibration, skip.
    let g = group(None, None);
    let label = adw::EntryRow::builder().title(t("Label")).text(&start.label).build();
    crate::ui::hint::fits(&label);
    label.add_prefix(&gtk::Image::from_icon_name("clockctrl-label-symbolic"));
    if let Some(text) = label.delegate().and_downcast::<gtk::Text>() {
        text.set_max_length(60);
    }
    g.add(&label);
    let ringtone = Rc::new(RefCell::new(start.ringtone.clone()));
    let sound_row = nav_row(t("Sound"), Some(&ringtone_name(start.ringtone.as_deref())), Some("folder-music-symbolic"), || {});
    {
        let (rt, row) = (ringtone.clone(), sound_row.clone());
        let w = win.clone();
        sound_row.connect_activated(move |_| {
            let (rt, row) = (rt.clone(), row.clone());
            let cur = rt.borrow().clone();
            sound_sheet(w.widget(), cur, move |v| {
                row.set_subtitle(&glib::markup_escape_text(&ringtone_name(v.as_deref())));
                rt.replace(v);
            });
        });
    }
    g.add(&sound_row);
    let vibrate = Rc::new(Cell::new(start.vibrate));
    {
        let v = vibrate.clone();
        g.add(&switch_row(t("Vibrate"), None, Some("clockctrl-vibration-symbolic"), start.vibrate, move |on| v.set(on)));
    }
    if let Some(o) = original.as_ref().filter(|o| o.enabled && o.repeating()) {
        let skipping = o.skip_until > now_ms();
        let (w, o2) = (win.clone(), o.clone());
        g.add(&action_row(if skipping { t("Don't skip the next alarm") } else { t("Skip the next alarm") }, Some(t("Only the next ring; it repeats as usual after that")), Some("clockctrl-skip-next-symbolic"), move || {
            if o2.skip_until > now_ms() {
                ops::save_alarm(Alarm { skip_until: 0, ..o2.clone() });
            } else {
                ops::skip_next(o2.id);
            }
            w.nav().pop();
        }));
    }
    col.append(&g);

    // Waking up.
    let g = group(Some(t("Waking up")), Some(t("Sunrise slowly brightens the screen from a deep warm colour to white before the alarm, then the sound fades in. If you're using the phone then, a quiet notification shows instead. With a sum, Dismiss asks you to solve it first; Snooze stays one tap, and after 3 wrong answers you get a new sum.")));
    let sun = Rc::new(Cell::new(start.sunrise_minutes));
    let sun_name = |m: i32| if m == 0 { t("Off").to_string() } else { f("{n} min before", &[("n", &m)]) };
    let sun_opts: Vec<(i32, String)> = std::iter::once(0).chain(sunrise::CHOICES).map(|m| (m, sun_name(m))).collect();
    let sun_row = nav_row(t("Sunrise"), Some(&sun_name(start.sunrise_minutes)), Some("daytime-sunrise-symbolic"), || {});
    {
        let (s, row, w) = (sun.clone(), sun_row.clone(), win.clone());
        sun_row.connect_activated(move |_| {
            let (s, row) = (s.clone(), row.clone());
            choice_sheet(w.widget(), t("Sunrise"), sun_opts.clone(), Some(s.get()), move |m| {
                s.set(m);
                row.set_subtitle(&glib::markup_escape_text(&sun_name(m)));
            });
        });
    }
    g.add(&sun_row);
    let ch = Rc::new(Cell::new(start.challenge));
    let ch_opts: Vec<(i32, String)> = vec![(challenge::OFF, t("Off").into()), (challenge::EASY, t("Easy (7 + 12)").into()), (challenge::MEDIUM, t("Medium (47 + 36, 7 × 8)").into()), (challenge::HARD, t("Hard (7 × 14 + 38)").into())];
    let ch_name = { let o = ch_opts.clone(); move |v: i32| o.iter().find(|(x, _)| *x == v).map(|(_, n)| n.clone()).unwrap_or_default() };
    let ch_row = nav_row(t("Solve a sum to dismiss"), Some(&ch_name(start.challenge)), Some("accessories-calculator-symbolic"), || {});
    {
        let (c, row, w) = (ch.clone(), ch_row.clone(), win.clone());
        ch_row.connect_activated(move |_| {
            let (c, row, name) = (c.clone(), row.clone(), ch_name.clone());
            choice_sheet(w.widget(), t("Solve a sum to dismiss"), ch_opts.clone(), Some(c.get()), move |v| {
                c.set(v);
                row.set_subtitle(&glib::markup_escape_text(&name(v)));
            });
        });
    }
    g.add(&ch_row);
    col.append(&g);

    // The page, with Delete and Save at the top.
    let tv = adw::ToolbarView::new();
    let title = if original.is_none() { t("New alarm") } else { t("Edit alarm") };
    let hb = BackBar::new(title, None);
    let save_b = gtk::Button::builder().icon_name("object-select-symbolic").tooltip_text(t("Save")).css_classes(["square-button", "accent-icon"]).valign(gtk::Align::Center).build();
    hb.pack_end(&save_b);
    if let Some(o) = original.clone() {
        let w = win.clone();
        let del = square_button("user-trash-symbolic", t("Delete"), move || {
            let w2 = w.clone();
            confirm(w.widget(), t("Delete this alarm?"), t("It won't ring again."), t("Delete"), true, move || {
                ops::delete_alarm(o.id);
                w2.nav().pop();
            });
        });
        del.add_css_class("danger-icon");
        hb.pack_end(&del);
    }
    tv.add_top_bar(&hb.hb);
    tv.set_content(Some(&scrolled(&col)));
    let page = adw::NavigationPage::builder().title(title).child(&tv).build();
    {
        let w = win.clone();
        save_b.connect_clicked(move |_| {
            // Never an alarm at another time than the one typed.
            let typed = [&wrong_hour, &wrong_minute].map(|x| x.borrow().clone());
            w.dismiss_toasts();
            if typed.iter().any(Option::is_some) {
                let fields = [&hs, &ms];
                let [h, m] = [0, 1].map(|i| typed[i].clone().map_or_else(|| fields[i].text().to_string(), |x| if x.is_empty() { "--".into() } else { x }));
                let ap = if h24 { String::new() } else { format!("\u{a0}{}", tz::clock_parts(if pm.get() { 13 } else { 1 }, 0).1.unwrap_or_default()) };
                w.toast(&f("There is no time {time}. Correct it, then save.", &[("time", &format!("{h}:{m}{ap}"))]));
                // (The focus first: GTK makes a number of a field as it loses it.)
                if let Some(i) = typed.iter().position(Option::is_some) {
                    fields[i].grab_focus();
                }
                for (s, x) in fields.iter().zip(&typed) {
                    if let Some(x) = x {
                        s.set_text(x);
                        s.add_css_class("wrong");
                        s.select_region(0, -1);
                    }
                }
                return;
            }
            let (h, m) = (hour(), ms.value() as i32);
            let ds = days.borrow().clone();
            let changed = original.as_ref().is_none_or(|o| o.hour != h || o.minute != m || !o.same_days(&ds));
            let mut a = Alarm {
                hour: h,
                minute: m,
                days: ds,
                enabled: true,
                label: label.text().trim().chars().take(60).collect(),
                ringtone: ringtone.borrow().clone(),
                vibrate: vibrate.get(),
                sunrise_minutes: sun.get(),
                challenge: ch.get(),
                skip_until: if changed { 0 } else { start.skip_until },
                date: if changed { None } else { start.date.clone() },
                ..start.clone()
            };
            if a.id < 0 {
                a.id = store::new_id();
            }
            let next = a.next(now_ms());
            ops::save_alarm(a);
            if let Some(n) = next {
                w.toast(&f("Alarm rings {when}", &[("when", &tz::until_text(n - now_ms()))]));
            }
            w.nav().pop();
        });
    }
    win.push(&page);
}
