// SPDX-License-Identifier: GPL-3.0-only
//! The Timer tab (TimerScreen.kt): type a time like on a microwave or tap a preset, then several
//! timers at once with pause, +1 min, reset and a name.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use adw::prelude::*;

use crate::data::model::Timer;
use crate::data::paths::now_ms;
use crate::data::store;
use crate::data::tz::format_ms;
use crate::events::{self, Event};
use crate::i18n::{f, t};
use crate::svc::{ops, ring};
use crate::ui::widgets::*;
use crate::ui::window::Window;

const MAX_MS: i64 = (99 * 3600 + 59 * 60 + 59) * 1000;

pub fn view(win: &Window) -> gtk::Widget {
    let root = vbox(0);
    let adding = Rc::new(Cell::new(false));
    let trailing = hbox(0);
    root.append(&crate::ui::home::tab_title(win, t("Timer"), None, Some(trailing.upcast_ref())));
    let warnings = vbox(6);
    warnings.set_margin_start(20);
    warnings.set_margin_end(20);
    root.append(&warnings);
    let body = vbox(0);
    body.set_vexpand(true);
    root.append(&body);
    let tickers: Rc<RefCell<Vec<Rc<dyn Fn(i64)>>>> = Rc::new(RefCell::new(vec![]));

    let fill: Rc<RefCell<Option<Rc<dyn Fn()>>>> = Rc::new(RefCell::new(None));
    let refill = {
        let fill = fill.clone();
        move || {
            if let Some(f) = fill.borrow().clone() {
                f();
            }
        }
    };
    // Starts the quarter-second ticks again (they stop while no timer runs).
    let restart: Rc<RefCell<Option<Rc<dyn Fn()>>>> = Rc::default();
    let f: Rc<dyn Fn()> = {
        let (w, body, trailing, adding, tickers, refill, restart) = (win.clone(), body.clone(), trailing.clone(), adding.clone(), tickers.clone(), refill.clone(), restart.clone());
        Rc::new(move || {
            let d = store::get();
            clear(&warnings);
            crate::ui::alarms::unsaved_card(&warnings);
            clear(&trailing);
            if !d.timers.is_empty() {
                let (a, r) = (adding.clone(), refill.clone());
                let on = adding.get();
                trailing.append(&square_button(if on { "window-close-symbolic" } else { "list-add-symbolic" }, if on { t("Cancel") } else { t("Add timer") }, move || {
                    a.set(!a.get());
                    r();
                }));
            }
            clear(&body);
            tickers.borrow_mut().clear();
            if adding.get() || d.timers.is_empty() {
                let (a, r) = (adding.clone(), refill.clone());
                body.append(&input(Rc::new(move |ms| {
                    ops::add_timer(ms, "", true);
                    a.set(false);
                    r();
                })));
                return;
            }
            let list = vbox(10);
            list.set_margin_start(12);
            list.set_margin_end(12);
            list.set_margin_top(6);
            list.set_margin_bottom(24);
            // Newest first.
            for tm in d.timers.iter().rev() {
                let (c, tick) = card(&w, tm);
                list.append(&c);
                // Only a running timer changes on its own: paused ones and ones at their full time
                // are drawn once (ticking them redrew the tab 20 times a second for nothing).
                if tm.running() {
                    tickers.borrow_mut().push(tick);
                }
            }
            let again = restart.borrow().clone();
            if let Some(again) = again {
                again();
            }
            let sc = scrolled(&list);
            sc.add_css_class("tab-content");
            body.append(&sc);
        })
    };
    fill.replace(Some(f.clone()));
    f();
    {
        // The input stays while you type; the list follows every change.
        let (f2, adding) = (f.clone(), adding.clone());
        events::on(Event::Clock, &root, move || {
            if !adding.get() || store::get().timers.is_empty() {
                f2();
            }
        });
    }
    let again = crate::ui::widgets::every_while_mapped(&root, std::time::Duration::from_millis(250), move || {
        let now = now_ms();
        let list: Vec<_> = tickers.borrow().clone();
        for tk in &list {
            tk(now);
        }
        !list.is_empty()
    });
    restart.replace(Some(again));
    root.upcast()
}

fn pill(text: &str, icon_name: &str, class: &str, on: impl Fn() + 'static) -> gtk::Button {
    let content = adw::ButtonContent::builder().icon_name(icon_name).label(text).build();
    let b = gtk::Button::builder().child(&content).css_classes(["timer-pill", class]).hexpand(true).build();
    b.connect_clicked(move |_| on());
    b
}

fn card(win: &Window, tm: &Timer) -> (gtk::Widget, Rc<dyn Fn(i64)>) {
    let ringing = tm.ringing;
    let c = vbox(12);
    c.add_css_class("timer-card");
    if ringing {
        c.add_css_class("ringing");
    }
    let top = hbox(6);
    let name = if tm.label.is_empty() { f("{time} timer", &[("time", &format_ms(tm.length_ms, false))]) } else { tm.label.clone() };
    top.append(&gtk::Label::builder().label(name.to_uppercase()).xalign(0.0).hexpand(true).ellipsize(gtk::pango::EllipsizeMode::End).css_classes(["label-strong", "timer-name"]).build());
    if !ringing {
        let (w, id, label) = (win.clone(), tm.id, tm.label.clone());
        let e = square_button("document-edit-symbolic", t("Timer label"), move || {
            name_dialog(w.widget(), t("Timer label"), &label, 60, move |l| ops::rename_timer(id, &l));
        });
        e.add_css_class("small");
        top.append(&e);
    }
    let id = tm.id;
    let del = square_button("user-trash-symbolic", t("Delete"), move || ops::delete_timer(id));
    del.add_css_class("small");
    top.append(&del);
    c.append(&top);
    let time = gtk::Label::builder().xalign(0.0).css_classes(["hero-num", "timer-time"]).wrap(true).build();
    // (12 beside the card and 16 inside it, and its edge.)
    fit_time(&time, 58);
    c.append(&time);
    let bar = gtk::ProgressBar::builder().css_classes(["timer-progress"]).build();
    if tm.running() {
        bar.add_css_class("running");
    }
    bar.set_visible(!ringing);
    c.append(&bar);
    // (Not equally wide: at large text the German names didn't fit twice the longest.)
    let row = hbox(8);
    fit_row(&row, 58);
    if ringing {
        row.append(&pill(t("Stop"), "window-close-symbolic", "on-accent", move || {
            ring::stop_timer(Some(id));
        }));
        row.append(&pill(t("+1 min"), "list-add-symbolic", "on-accent", move || ops::add_minute(id)));
    } else if tm.running() {
        row.append(&pill(t("Pause"), "media-playback-pause-symbolic", "accent", move || ops::pause_timer(id)));
        row.append(&pill(t("+1 min"), "list-add-symbolic", "raised", move || ops::add_minute(id)));
    } else {
        row.append(&pill(if tm.is_reset() { t("Start") } else { t("Resume") }, "media-playback-start-symbolic", "accent", move || ops::resume_timer(id)));
        let r = pill(t("Reset"), "clockctrl-replay-symbolic", "raised", move || ops::reset_timer(id));
        r.set_sensitive(!tm.is_reset());
        row.append(&r);
    }
    c.append(&row);
    let tm2 = tm.clone();
    let tick: Rc<dyn Fn(i64)> = Rc::new(move |now| {
        if tm2.ringing {
            time.set_label(t("Time's up"));
            return;
        }
        let left = tm2.left(now);
        time.set_label(&format_ms(left + if tm2.running() { 999 } else { 0 }, false));
        bar.set_fraction(if tm2.length_ms > 0 { left as f64 / tm2.length_ms as f64 } else { 0.0 });
    });
    tick(now_ms());
    (c.upcast(), tick)
}

/// Typing a time like on a microwave: digits fill in from the right (hh:mm:ss). Plus presets.
fn input(on_start: Rc<dyn Fn(i64)>) -> gtk::Widget {
    let col = vbox(12);
    col.set_halign(gtk::Align::Center);
    col.set_margin_start(12);
    col.set_margin_end(12);
    col.set_margin_bottom(24);
    col.set_width_request(320);
    let digits = Rc::new(RefCell::new(String::new()));
    let readout = hbox(4);
    readout.set_halign(gtk::Align::Center);
    let parts: Vec<gtk::Label> = (0..3).map(|_| gtk::Label::builder().css_classes(["hero-num", "timer-input"]).build()).collect();
    for (i, u) in ["h", "m", "s"].iter().enumerate() {
        readout.append(&parts[i]);
        readout.append(&gtk::Label::builder().label(*u).css_classes(["label-strong", "dim-label"]).valign(gtk::Align::End).margin_bottom(10).margin_end(6).build());
    }
    let back = gtk::Button::builder().icon_name("clockctrl-backspace-symbolic").tooltip_text(t("Delete digit")).css_classes(["square-button", "small"]).valign(gtk::Align::End).margin_bottom(6).build();
    readout.append(&back);
    fit_readout(&readout, &parts);
    col.append(&readout);
    let start = gtk::Button::builder().child(&adw::ButtonContent::builder().icon_name("media-playback-start-symbolic").label(t("Start")).build()).css_classes(["accent-button"]).build();
    let show: Rc<dyn Fn()> = {
        let (digits, parts, start, back) = (digits.clone(), parts.clone(), start.clone(), back.clone());
        Rc::new(move || {
            let d = digits.borrow();
            let padded = format!("{:0>6}", *d);
            for (i, p) in parts.iter().enumerate() {
                p.set_label(&padded[i * 2..i * 2 + 2]);
                let set = d.len() > 4 - i * 2;
                if set {
                    p.remove_css_class("unset");
                } else {
                    p.add_css_class("unset");
                }
            }
            back.set_sensitive(!d.is_empty());
            start.set_sensitive((1000..=MAX_MS).contains(&total(&d)));
        })
    };
    {
        let (d2, s2) = (digits.clone(), show.clone());
        back.connect_clicked(move |_| {
            d2.borrow_mut().pop();
            s2();
        });
        let (digits, show) = (digits.clone(), show.clone());
        let long = gtk::GestureLongPress::new();
        long.connect_pressed(move |_, _, _| {
            crate::app::feedback(crate::haptic::FIRM);
            digits.borrow_mut().clear();
            show();
        });
        back.add_controller(long);
    }
    // Sharing the row (Android's weight(1f)); not homogeneous, which made it five times the widest
    // chip ("30 Min" at 1.25 text size: wider than the phone).
    // In large text on more than one line.
    let presets = adw::WrapBox::builder().child_spacing(8).line_spacing(8).justify(adw::JustifyMode::Fill).justify_last_line(true).build();
    for m in [1, 3, 5, 10, 30] {
        let b = gtk::Button::builder().label(f("{n} min", &[("n", &m)])).css_classes(["preset-chip"]).hexpand(true).build();
        let s = on_start.clone();
        b.connect_clicked(move |_| s(m * 60_000));
        presets.append(&b);
    }
    col.append(&presets);
    let grid = gtk::Grid::builder().row_spacing(10).column_spacing(10).column_homogeneous(true).build();
    for (i, k) in ["1", "2", "3", "4", "5", "6", "7", "8", "9", "00", "0"].iter().enumerate() {
        let b = gtk::Button::builder().label(*k).css_classes(["pkey"]).build();
        let (digits, show, k) = (digits.clone(), show.clone(), k.to_string());
        b.connect_clicked(move |_| {
            let mut d = digits.borrow_mut();
            let next: String = format!("{d}{k}").trim_start_matches('0').chars().take(6).collect();
            *d = next;
            drop(d);
            show();
        });
        grid.attach(&b, (i % 3) as i32, (i / 3) as i32, 1, 1);
    }
    col.append(&grid);
    {
        let (digits, show) = (digits.clone(), show.clone());
        start.connect_clicked(move |_| {
            let ms = total(&digits.borrow());
            digits.borrow_mut().clear();
            show();
            on_start(ms);
        });
    }
    col.append(&start);
    show();
    let sc = scrolled(&col);
    sc.add_css_class("tab-content");
    sc.upcast()
}

/// Large text: the digits get smaller until the whole line is as wide as the screen at most (the page was wider then).
fn fit_readout(readout: &gtk::Box, parts: &[gtk::Label]) {
    let parts = parts.to_vec();
    readout.connect_map(move |r| {
        let parts = parts.clone();
        r.add_tick_callback(move |r, _| {
            let Some(root) = r.root().filter(|w| w.width() > 0) else { return gtk::glib::ControlFlow::Continue };
            let screen = root.surface().and_then(|s| s.display().monitor_at_surface(&s)).map_or(0, |m| m.geometry().width());
            let room = if screen > 0 { root.width().min(screen) } else { root.width() } - 24;
            let wide = |w: &gtk::Widget| w.measure(gtk::Orientation::Horizontal, -1).0;
            let mut scale = 1.0;
            parts.iter().for_each(|p| p.set_attributes(None));
            // (More than once: the space between the digits doesn't get smaller with them.)
            for _ in 0..4 {
                let (all, digits) = (wide(r.upcast_ref()), parts.iter().map(|p| wide(p.upcast_ref())).sum::<i32>());
                let left = room - (all - digits);
                if all <= room || left <= 0 || digits <= 0 {
                    break;
                }
                scale *= f64::from(left) / f64::from(digits) * 0.97;
                let small = gtk::pango::AttrList::new();
                small.insert(gtk::pango::AttrFloat::new_scale(scale));
                parts.iter().for_each(|p| p.set_attributes(Some(&small)));
            }
            gtk::glib::ControlFlow::Break
        });
    });
}

fn total(digits: &str) -> i64 {
    let p = format!("{digits:0>6}");
    let n = |i: usize| p[i..i + 2].parse::<i64>().unwrap_or(0);
    (n(0) * 3600 + n(2) * 60 + n(4)) * 1000
}
