// SPDX-License-Identifier: GPL-3.0-only
//! The Stopwatch tab (StopwatchScreen.kt): start, lap, pause and reset, with the fastest and
//! slowest laps marked. Copy the laps or save them as a CSV file.

use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;
use gtk::gio;

use crate::data::backup;
use crate::data::paths::now_ms;
use crate::data::store;
use crate::data::tz::format_ms;
use crate::events::{self, Event};
use crate::i18n::{f, t};
use crate::svc::ops;
use crate::ui::widgets::*;
use crate::ui::window::Window;

fn big(text: &str, icon_name: &str, accent: bool, on: impl Fn() + 'static) -> gtk::Button {
    let content = adw::ButtonContent::builder().icon_name(icon_name).label(text).build();
    let b = gtk::Button::builder().child(&content).css_classes(["watch-button", if accent { "accent" } else { "plain" }]).hexpand(true).build();
    b.connect_clicked(move |_| on());
    b
}

pub fn view(win: &Window) -> gtk::Widget {
    let root = vbox(0);
    root.append(&crate::ui::home::tab_title(win, t("Stopwatch"), None, None));
    let top = vbox(6);
    top.set_margin_start(12);
    top.set_margin_end(12);
    let readout = gtk::Label::builder().css_classes(["hero-num", "watch-time"]).build();
    fit_time(&readout, 24);
    let lap_line = gtk::Label::builder().css_classes(["mono", "dim-label"]).build();
    top.append(&readout);
    top.append(&lap_line);
    let buttons = gtk::Box::builder().orientation(gtk::Orientation::Horizontal).spacing(12).homogeneous(true).margin_top(12).build();
    fit_row(&buttons, 24);
    let bclamp = adw::Clamp::builder().maximum_size(420).child(&buttons).build();
    top.append(&bclamp);
    root.append(&top);
    // (Two lines when both names don't fit next to each other.)
    let actions = adw::WrapBox::builder().child_spacing(6).line_spacing(0).align(1.0).build();
    actions.set_margin_start(12);
    actions.set_margin_end(12);
    actions.set_margin_top(6);
    root.append(&actions);
    let laps = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).css_classes(["laps"]).build();
    let sc = scrolled(&laps);
    sc.add_css_class("tab-content");
    root.append(&sc);

    let last_state: Rc<RefCell<Option<crate::data::model::Stopwatch>>> = Rc::new(RefCell::new(None));
    let fill: Rc<dyn Fn()> = {
        let (w, buttons, actions, laps, last_state) = (win.clone(), buttons.clone(), actions.clone(), laps.clone(), last_state.clone());
        Rc::new(move || {
            let sw = store::get().stopwatch;
            let prev = last_state.replace(Some(sw.clone()));
            if prev.as_ref() == Some(&sw) {
                return;
            }
            // Easter egg: stopping the stopwatch at exactly 10.00 seconds.
            if prev.is_some_and(|p| p.running()) && !sw.running() && sw.accumulated_ms / 10 == 1000 {
                crate::ui::egg::fire(&w, t("Exactly 10.00 seconds 🥇"));
            }
            // (The keyboard's focus goes with its button: the new one at the same place gets it.)
            let mut at = None;
            if let Some(c) = buttons.focus_child() {
                at = Some(std::iter::successors(c.prev_sibling(), |x| x.prev_sibling()).count());
            }
            clear(&buttons);
            // (Hidden and shown again: other names, so [fit_row] looks again.)
            buttons.set_visible(false);
            if sw.running() {
                buttons.append(&big(t("Lap"), "clockctrl-flag-symbolic", false, || ops::watch_lap(true)));
                buttons.append(&big(t("Pause"), "media-playback-pause-symbolic", true, || ops::watch_pause(true)));
            } else if sw.accumulated_ms > 0 {
                buttons.append(&big(t("Reset"), "clockctrl-replay-symbolic", false, || ops::watch_reset(true)));
                buttons.append(&big(t("Resume"), "media-playback-start-symbolic", true, || ops::watch_start(true)));
            } else {
                buttons.append(&big(t("Start"), "media-playback-start-symbolic", true, || ops::watch_start(true)));
            }
            buttons.set_visible(true);
            if let Some(at) = at {
                if let Some(b) = std::iter::successors(buttons.first_child(), |x| x.next_sibling()).nth(at).or_else(|| buttons.last_child()) {
                    b.grab_focus();
                }
            }
            actions.remove_all();
            while let Some(c) = laps.first_child() {
                laps.remove(&c);
            }
            if sw.laps.is_empty() {
                return;
            }
            let splits = sw.laps.clone();
            let s2 = splits.clone();
            actions.append(&gtk::Button::builder().child(&adw::ButtonContent::builder().icon_name("edit-copy-symbolic").label(t("Copy laps")).build()).css_classes(["flat", "accent-text"]).build());
            if let Some(b) = actions.last_child().and_downcast::<gtk::Button>() {
                let w2 = w.clone();
                b.connect_clicked(move |_| {
                    copy(&backup::laps_text(&s2, |n| f("Lap {n}", &[("n", &n)])));
                    w2.toast(t("Copied"));
                });
            }
            let save = gtk::Button::builder().child(&adw::ButtonContent::builder().icon_name("clockctrl-download-symbolic").label(t("Save as CSV")).build()).css_classes(["flat", "accent-text"]).build();
            let (w2, s3) = (w.clone(), splits.clone());
            save.connect_clicked(move |_| save_csv(&w2, s3.clone()));
            actions.append(&save);
            let lap_times: Vec<i64> = splits.iter().enumerate().map(|(i, x)| x - if i == 0 { 0 } else { splits[i - 1] }).collect();
            let (best, worst) = if lap_times.len() > 1 {
                let min = *lap_times.iter().min().unwrap_or(&0);
                let max = *lap_times.iter().max().unwrap_or(&0);
                (lap_times.iter().position(|x| *x == min), lap_times.iter().position(|x| *x == max))
            } else {
                (None, None)
            };
            for (i, lap) in lap_times.iter().enumerate().rev() {
                let r = hbox(12);
                r.add_css_class("lap-row");
                let class = if Some(i) == best { Some("best") } else if Some(i) == worst { Some("worst") } else { None };
                let name = gtk::Label::builder().label(f("Lap {n}", &[("n", &(i + 1))])).xalign(0.0).hexpand(true).build();
                let lt = gtk::Label::builder().label(format_ms(*lap, true)).css_classes(["mono", "lap-time"]).xalign(1.0).build();
                if let Some(c) = class {
                    name.add_css_class(c);
                    lt.add_css_class(c);
                }
                r.append(&name);
                // Under each other at large text: side by side they were wider than the screen.
                let large = gtk::Settings::default().is_some_and(|s| s.gtk_xft_dpi() > 155_000);
                let times = if large { vbox(2) } else { hbox(30) };
                times.append(&lt);
                times.append(&gtk::Label::builder().label(format_ms(splits[i], true)).css_classes(["mono", "dim-label", "lap-time"]).xalign(1.0).build());
                r.append(&times);
                laps.append(&r);
            }
        })
    };
    fill();
    let f2 = fill.clone();
    let kick: std::rc::Rc<std::cell::RefCell<Option<std::rc::Rc<dyn Fn()>>>> = Default::default();
    let k2 = kick.clone();
    events::on(Event::Clock, &root, move || {
        f2();
        // Started (or lapped): tick again.
        if let Some(k) = k2.borrow().clone() {
            k();
        }
    });
    // The running time redraws many times a second.
    let ticker = crate::ui::widgets::every_while_mapped(&root, std::time::Duration::from_millis(40), move || {
        let sw = store::get().stopwatch;
        let now = now_ms();
        let e = sw.elapsed(now);
        readout.set_label(&format_ms(e, true));
        if e >= 3_600_000 {
            readout.add_css_class("long");
        } else {
            readout.remove_css_class("long");
        }
        let show = sw.running() && !sw.laps.is_empty();
        lap_line.set_visible(show);
        if show {
            lap_line.set_label(&format!("{} · {}", f("Lap {n}", &[("n", &(sw.laps.len() + 1))]), format_ms(e - sw.laps.last().copied().unwrap_or(0), true)));
        }
        sw.running()
    });
    kick.replace(Some(ticker));
    // (A low window, a phone on its side: the whole page scrolls, or the laps had no room.)
    // (80 of it lie under the tab bar.)
    sc.set_min_content_height(190);
    gtk::ScrolledWindow::builder().hscrollbar_policy(gtk::PolicyType::Never).child(&root).build().upcast()
}

fn save_csv(win: &Window, splits: Vec<i64>) {
    crate::data::lock::expect_return();
    let d = gtk::FileDialog::builder().initial_name(format!("clockctrl-laps-{}.csv", crate::ui::util::today_iso())).modal(true).build();
    let w = win.clone();
    d.save(Some(win.widget()), gio::Cancellable::NONE, move |res| {
        let Ok(file) = res else { return };
        let text = backup::laps_csv(&splits, [t("Lap"), t("Lap time"), t("Total")]);
        let ok = file.path().is_some_and(|p| crate::data::save_as::write(&p, text.as_bytes()).is_ok());
        w.toast(if ok { t("Laps saved as a CSV file") } else { t("Couldn't save the laps") });
    });
}
