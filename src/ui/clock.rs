// SPDX-License-Identifier: GPL-3.0-only
//! The Clock tab (ClockScreen.kt): the time here inside one glowing ring that fills as the hour
//! (or, with seconds on, the minute) goes by, the next alarm, and your world clock cities. And
//! the city picker.

use std::rc::Rc;

use adw::prelude::*;
use gtk::glib;

use crate::data::paths::now_ms;
use crate::data::{settings, store, tz};
use crate::events::{self, Event};
use crate::i18n::{f, t};
use crate::ui::widgets::*;
use crate::ui::window::Window;

/// The Pulse ring: a track and an accent arc for [fraction] (0..1).
fn ring(fraction: Rc<std::cell::Cell<f64>>) -> gtk::DrawingArea {
    let a = gtk::DrawingArea::builder().content_width(260).content_height(260).css_classes(["pulse-ring"]).halign(gtk::Align::Center).build();
    a.set_draw_func(move |area, cr, w, h| {
        let size = w.min(h) as f64;
        let (cx, cy) = (w as f64 / 2.0, h as f64 / 2.0);
        let r = size / 2.0 - 10.0;
        let accent = area.color();
        cr.set_line_width(10.0);
        cr.set_line_cap(gtk::cairo::LineCap::Round);
        cr.set_source_rgba(accent.red() as f64, accent.green() as f64, accent.blue() as f64, 0.16);
        cr.arc(cx, cy, r, 0.0, std::f64::consts::TAU);
        let _ = cr.stroke();
        let fr = fraction.get().clamp(0.0, 1.0);
        if fr > 0.0 {
            let start = -std::f64::consts::FRAC_PI_2;
            // A soft glow under the arc.
            cr.set_line_width(18.0);
            cr.set_source_rgba(accent.red() as f64, accent.green() as f64, accent.blue() as f64, 0.18);
            cr.arc(cx, cy, r, start, start + fr * std::f64::consts::TAU);
            let _ = cr.stroke();
            cr.set_line_width(10.0);
            cr.set_source_rgba(accent.red() as f64, accent.green() as f64, accent.blue() as f64, 1.0);
            cr.arc(cx, cy, r, start, start + fr * std::f64::consts::TAU);
            let _ = cr.stroke();
        }
    });
    a
}

pub fn view(win: &Window) -> gtk::Widget {
    let root = vbox(0);
    let w = win.clone();
    let add = square_button("list-add-symbolic", t("Add city"), move || city_picker(&w));
    let col = vbox(10);
    col.set_margin_bottom(24);
    col.append(&crate::ui::home::tab_title(t("Clock"), None, Some(add.upcast_ref())));

    // The hero.
    let fraction = Rc::new(std::cell::Cell::new(0.0));
    let hero = gtk::Overlay::new();
    let area = ring(fraction.clone());
    hero.set_child(Some(&area));
    let inner = vbox(2);
    inner.set_halign(gtk::Align::Center);
    inner.set_valign(gtk::Align::Center);
    let place = gtk::Label::builder().css_classes(["hero-place"]).build();
    let time_row = hbox(4);
    time_row.set_halign(gtk::Align::Center);
    let time = gtk::Label::builder().css_classes(["readout", "hero-time"]).build();
    let unit = gtk::Label::builder().css_classes(["label-strong"]).valign(gtk::Align::End).margin_bottom(10).build();
    time_row.append(&time);
    time_row.append(&unit);
    inner.append(&place);
    inner.append(&time_row);
    hero.add_overlay(&inner);
    col.append(&hero);
    let date = gtk::Label::builder().css_classes(["hero-date"]).wrap(true).justify(gtk::Justification::Center).build();
    let next = gtk::Label::builder().css_classes(["mono", "dim-label"]).build();
    col.append(&date);
    col.append(&next);

    let cities = vbox(10);
    cities.set_margin_start(12);
    cities.set_margin_end(12);
    cities.set_margin_top(8);
    col.append(&cities);
    let sc = scrolled(&col);
    sc.add_css_class("tab-content");
    root.append(&sc);

    let tick: Rc<dyn Fn()> = {
        let (place, time, unit, date, next, area, fraction) = (place.clone(), time.clone(), unit.clone(), date.clone(), next.clone(), area.clone(), fraction.clone());
        Rc::new(move || {
            let s = settings::load();
            let now = now_ms();
            let local = tz::local_at(now);
            let (tx, ap) = tz::clock_parts(local.hour(), local.minute());
            time.set_label(&if s.show_seconds { format!("{tx}:{:02}", local.second()) } else { tx });
            unit.set_label(ap.unwrap_or(""));
            unit.set_visible(ap.is_some());
            // Easter egg: at 13:37 the clock admits it's leet.
            place.set_label(&if local.hour() == 13 && local.minute() == 37 { t("13:37 · leet 😎").to_string() } else { tz::city_name(&tz::local_id()) });
            fraction.set(if s.show_seconds { local.second() as f64 / 60.0 } else { local.minute() as f64 / 60.0 });
            area.queue_draw();
            date.set_label(&tz::date_full(&local));
            match store::get().next_alarm(now) {
                Some((_, at)) => {
                    let d = tz::local_at(at);
                    next.set_label(&f("Next alarm {day} {time}", &[("day", &tz::day_short(d.day_of_week())), ("time", &tz::clock_text(d.hour(), d.minute()))]));
                    next.set_visible(true);
                }
                None => next.set_visible(false),
            }
        })
    };
    let fill: Rc<dyn Fn()> = {
        let (w, cities) = (win.clone(), cities.clone());
        Rc::new(move || {
            clear(&cities);
            let d = store::get();
            if d.cities.is_empty() {
                let w2 = w.clone();
                let m = message_view("clockctrl-public-symbolic", t("No other cities"), Some(t("Add cities to see their time next to yours.")), Some((t("Add city"), Box::new(move || city_picker(&w2)))));
                m.set_margin_top(8);
                cities.append(&m);
            } else {
                for id in &d.cities {
                    if let Some(r) = city_row(id) {
                        cities.append(&r);
                    }
                }
            }
        })
    };
    tick();
    fill();
    {
        let (t2, f2) = (tick.clone(), fill.clone());
        events::on(Event::Clock, &root, move || {
            t2();
            f2();
        });
        let t2 = tick.clone();
        events::on(Event::Settings, &root, move || t2());
    }
    let weak = root.downgrade();
    let mut last_min = -1;
    glib::timeout_add_local(std::time::Duration::from_millis(1000), move || {
        let Some(r) = weak.upgrade() else { return glib::ControlFlow::Break };
        if r.is_mapped() {
            tick();
            // The cities' times move on each minute.
            let m = tz::local_at(now_ms()).minute();
            if m != last_min {
                last_min = m;
                fill();
            }
        }
        glib::ControlFlow::Continue
    });
    root.upcast()
}

fn city_row(id: &str) -> Option<gtk::Widget> {
    let z = tz::zone(id)?;
    let now = now_ms();
    let there = tz::at(now, &z);
    let here = tz::local_at(now);
    let diff_min = (there.utc_offset().as_seconds() - here.utc_offset().as_seconds()) / 60;
    let day = match (there.year(), there.day_of_year()).cmp(&(here.year(), here.day_of_year())) {
        std::cmp::Ordering::Equal => t("Today"),
        std::cmp::Ordering::Greater => t("Tomorrow"),
        std::cmp::Ordering::Less => t("Yesterday"),
    };
    let diff = if diff_min == 0 {
        t("Same time").to_string()
    } else if diff_min % 60 == 0 {
        format!("{:+} h", diff_min / 60)
    } else {
        format!("{:+} h {:02}", diff_min / 60, (diff_min % 60).abs())
    };
    let c = hbox(8);
    c.add_css_class("ctrl-card");
    let left = vbox(2);
    left.set_hexpand(true);
    left.set_valign(gtk::Align::Center);
    left.append(&gtk::Label::builder().label(tz::city_name(id)).xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::End).css_classes(["heading"]).build());
    left.append(&gtk::Label::builder().label(format!("{day} · {diff}")).xalign(0.0).css_classes(["mono", "dim-label"]).build());
    c.append(&left);
    c.append(&gtk::Label::builder().label(tz::clock_text(there.hour(), there.minute())).css_classes(["readout", "city-time"]).valign(gtk::Align::Center).build());
    let id2 = id.to_string();
    let del = square_button("user-trash-symbolic", t("Remove city"), move || {
        let id3 = id2.clone();
        store::update(|d| d.cities.retain(|c| *c != id3));
    });
    del.add_css_class("small");
    c.append(&del);
    Some(c.upcast())
}

/// Every city the phone knows a time zone for, searchable by city, zone and offset.
pub fn city_picker(win: &Window) {
    let col = vbox(6);
    let search = gtk::SearchEntry::builder().placeholder_text(t("Search a city or time zone")).margin_start(12).margin_end(12).margin_top(6).build();
    col.append(&search);
    let now = now_ms();
    let all: Vec<(String, String)> = tz::all_zones().into_iter().map(|id| {
        let label = format!("{} · {}", tz::offset_label(&id, now), id.split('/').next().unwrap_or(""));
        (id, label)
    }).collect();
    let all = Rc::new(all);
    let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).css_classes(["city-list"]).build();
    let sc = gtk::ScrolledWindow::builder().hscrollbar_policy(gtk::PolicyType::Never).vexpand(true).child(&adw::Clamp::builder().maximum_size(640).child(&list).build()).build();
    col.append(&sc);
    let page = sub_page(t("Add city"), "cities", &col);
    let fill: Rc<dyn Fn(String)> = {
        let (list, all, w) = (list.clone(), all.clone(), win.clone());
        Rc::new(move |q: String| {
            while let Some(c) = list.first_child() {
                list.remove(&c);
            }
            let q = q.trim().to_lowercase();
            let have = store::get().cities;
            for (id, label) in all.iter() {
                if !q.is_empty() && !(tz::city_name(id).to_lowercase().contains(&q) || label.to_lowercase().contains(&q) || id.to_lowercase().contains(&q)) {
                    continue;
                }
                let added = have.contains(id);
                let r = adw::ActionRow::builder().title(glib::markup_escape_text(&tz::city_name(id))).subtitle(glib::markup_escape_text(label)).activatable(!added).build();
                if added {
                    r.add_suffix(&gtk::Label::builder().label(t("Added")).css_classes(["mono", "accent"]).build());
                    r.add_css_class("dim-label");
                }
                let (id2, w2) = (id.clone(), w.clone());
                r.connect_activated(move |_| {
                    let id3 = id2.clone();
                    store::update(|d| {
                        if !d.cities.contains(&id3) {
                            d.cities.push(id3);
                        }
                    });
                    w2.nav().pop();
                });
                list.append(&r);
            }
        })
    };
    fill(String::new());
    let f2 = fill.clone();
    search.connect_search_changed(move |s| f2(s.text().chars().take(60).collect()));
    win.push(&page);
    search.grab_focus();
}
