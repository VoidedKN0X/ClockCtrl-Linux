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

/// The Pulse ring (CtrlHeroRing): a 236 ring with an 18 stroke, the track all round and the lit
/// part in the accent, lighter halfway round, with a soft glow under it. Moves to a new [fraction]
/// over 900 ms, as the Android ring animates; the returned setter starts that move.
fn ring() -> (gtk::Widget, Rc<dyn Fn(f64)>) {
    const SIZE: i32 = 236;
    const STROKE: f64 = 18.0;
    let area = gtk::DrawingArea::builder().content_width(SIZE).content_height(SIZE).halign(gtk::Align::Center).build();
    let shown = Rc::new(std::cell::Cell::new(0.0f64));
    let sh = shown.clone();
    let sg = shown.clone();
    area.set_draw_func(move |_, cr, w, h| {
        let pal = crate::theme::palette();
        let size = w.min(h) as f64;
        let (cx, cy) = (w as f64 / 2.0, h as f64 / 2.0);
        let r = size / 2.0 - (STROKE / 2.0 + 8.0);
        let set = |c: crate::theme::Rgb, a: f64| cr.set_source_rgba(c.0 as f64, c.1 as f64, c.2 as f64, a);
        set(pal.ring_track, 1.0);
        cr.set_line_width(STROKE);
        cr.arc(cx, cy, r, 0.0, std::f64::consts::TAU);
        let _ = cr.stroke();
        let sweep = sh.get() * std::f64::consts::TAU;
        if sweep <= 0.0 {
            return;
        }
        let start = -std::f64::consts::FRAC_PI_2;
        let light = pal.glow.lerp(crate::theme::Rgb(1.0, 1.0, 1.0), 0.45);
        // Drawn in short pieces so the colour runs along the ring (a sweep gradient): accent,
        // lighter halfway round, accent.
        cr.set_line_width(STROKE);
        let n = ((sweep / std::f64::consts::TAU) * 120.0).ceil().max(1.0) as usize;
        for i in 0..n {
            let a0 = start + sweep * i as f64 / n as f64;
            let a1 = start + sweep * (i + 1) as f64 / n as f64;
            let pos = ((a0 + a1) / 2.0 - start) / std::f64::consts::TAU;
            let f = 1.0 - (pos * 2.0 - 1.0).abs();
            set(pal.glow.lerp(light, f as f32), 1.0);
            cr.set_line_cap(if i > 0 && i + 1 < n { gtk::cairo::LineCap::Butt } else { gtk::cairo::LineCap::Round });
            cr.arc(cx, cy, r, a0, a1 + 0.002);
            let _ = cr.stroke();
        }
    });
    // Eases towards the target (tween 900 ms): fills up when the tab opens, then follows the clock.
    // (from, to, started); the frame clock only runs while the ring moves.
    let anim = Rc::new(std::cell::Cell::new((0.0f64, 0.0f64, std::time::Instant::now())));
    let moving = Rc::new(std::cell::Cell::new(false));
    let set: Rc<dyn Fn(f64)> = {
        let (area, anim, moving) = (area.downgrade(), anim.clone(), moving.clone());
        Rc::new(move |target: f64| {
            let target = target.clamp(0.0, 1.0);
            if (anim.get().1 - target).abs() < 1e-6 {
                return;
            }
            anim.set((shown.get(), target, std::time::Instant::now()));
            let Some(area) = area.upgrade() else { return };
            // With seconds shown the ring moves a little every second: drawn at once, together with the
            // seconds in the text. Easing there kept the screen drawing all the time (two thirds of a core).
            if !moving.get() && (target - shown.get()).abs() < 0.05 {
                shown.set(target);
                area.queue_draw();
                return;
            }
            if moving.replace(true) {
                return;
            }
            let (anim, moving, shown) = (anim.clone(), moving.clone(), shown.clone());
            area.add_tick_callback(move |a, _| {
                let (from, to, began) = anim.get();
                let p = (began.elapsed().as_secs_f64() / 0.9).min(1.0);
                shown.set(from + (to - from) * (1.0 - (1.0 - p).powi(3)));
                a.queue_draw();
                if p >= 1.0 {
                    moving.set(false);
                    gtk::glib::ControlFlow::Break
                } else {
                    gtk::glib::ControlFlow::Continue
                }
            });
        })
    };
    let a2 = area.downgrade();
    crate::theme::on_change(move || {
        if let Some(a) = a2.upgrade() {
            a.queue_draw();
        }
    });
    // The glow: a copy of the lit part at 55% (35% in light) under the ring, blurred 14 (glow.rs).
    let glow = crate::ui::glow::Glow::new(&crate::ui::flat::Flat::new(&area), 14.0, move |cr, w, h| {
        let sweep = sg.get() * std::f64::consts::TAU;
        if sweep <= 0.0 {
            return;
        }
        let pal = crate::theme::palette();
        let (cx, cy) = (w as f64 / 2.0, h as f64 / 2.0);
        let r = w.min(h) as f64 / 2.0 - (STROKE / 2.0 + 8.0);
        let start = -std::f64::consts::FRAC_PI_2;
        let light = pal.glow.lerp(crate::theme::Rgb(1.0, 1.0, 1.0), 0.45);
        let alpha = if pal.dark { 0.55 } else { 0.35 };
        cr.set_line_width(STROKE);
        let n = ((sweep / std::f64::consts::TAU) * 120.0).ceil().max(1.0) as usize;
        for i in 0..n {
            let a0 = start + sweep * i as f64 / n as f64;
            let a1 = start + sweep * (i + 1) as f64 / n as f64;
            let f = 1.0 - (((a0 + a1) / 2.0 - start) / std::f64::consts::TAU * 2.0 - 1.0).abs();
            let c = pal.glow.lerp(light, f as f32);
            cr.set_source_rgba(c.0 as f64, c.1 as f64, c.2 as f64, alpha);
            cr.set_line_cap(if i > 0 && i + 1 < n { gtk::cairo::LineCap::Butt } else { gtk::cairo::LineCap::Round });
            cr.arc(cx, cy, r, a0, a1 + 0.002);
            let _ = cr.stroke();
        }
    });
    (glow.upcast(), set)
}

pub fn view(win: &Window) -> gtk::Widget {
    let root = vbox(0);
    let w = win.clone();
    let add = square_button("list-add-symbolic", t("Add city"), move || city_picker(&w));
    let col = vbox(10);
    col.set_margin_bottom(24);
    col.append(&crate::ui::home::tab_title(win, t("Clock"), None, Some(add.upcast_ref())));

    // The hero (PulseRingHero): the time and the place inside the ring, the date and the next alarm under it.
    let hero = gtk::Overlay::new();
    hero.add_css_class("pulse-hero");
    let (area, set_fraction) = ring();
    hero.set_child(Some(&area));
    hero.set_halign(gtk::Align::Center);
    let inner = vbox(0);
    inner.set_halign(gtk::Align::Center);
    inner.set_valign(gtk::Align::Center);
    inner.set_margin_start(36);
    inner.set_margin_end(36);
    let time_row = hbox(2);
    time_row.set_halign(gtk::Align::Center);
    let time = gtk::Label::builder().css_classes(["hero-num", "hero-time"]).build();
    let unit = gtk::Label::builder().css_classes(["hero-unit"]).valign(gtk::Align::End).margin_bottom(8).build();
    time_row.append(&time);
    time_row.append(&unit);
    let place = gtk::Label::builder().css_classes(["hero-place"]).wrap(true).lines(2).justify(gtk::Justification::Center).build();
    inner.append(&time_row);
    inner.append(&place);
    hero.add_overlay(&inner);
    let date = gtk::Label::builder().css_classes(["hero-date"]).wrap(true).justify(gtk::Justification::Center).margin_top(14).margin_start(20).margin_end(20).build();
    let next = gtk::Label::builder().css_classes(["hero-sub"]).wrap(true).justify(gtk::Justification::Center).margin_start(20).margin_end(20).build();
    let hero_col = vbox(0);
    hero_col.set_margin_top(14);
    hero_col.set_margin_bottom(14);
    hero_col.append(&hero);
    hero_col.append(&date);
    hero_col.append(&next);
    col.append(&hero_col);

    let cities = vbox(10);
    cities.set_margin_start(20);
    cities.set_margin_end(20);
    col.append(&cities);
    let sc = scrolled(&col);
    sc.add_css_class("tab-content");
    root.append(&sc);

    let tick: Rc<dyn Fn()> = {
        let (place, time, unit, date, next, set_fraction) = (place.clone(), time.clone(), unit.clone(), date.clone(), next.clone(), set_fraction.clone());
        Rc::new(move || {
            let s = settings::load();
            let now = now_ms();
            let local = tz::local_at(now);
            let (tx, ap) = tz::clock_parts(local.hour(), local.minute());
            let value = if s.show_seconds { format!("{tx}:{:02}", local.second()) } else { tx };
            // The number shrinks to fit inside the ring when it's long (TextAutoSize).
            time.remove_css_class("fit");
            time.remove_css_class("fit-more");
            let len = value.chars().count() + ap.map(|a| a.chars().count() + 1).unwrap_or(0);
            if len > 10 {
                time.add_css_class("fit-more");
            } else if len > 6 {
                time.add_css_class("fit");
            }
            time.set_label(&value);
            unit.set_label(&ap.map(|a| format!(" {a}")).unwrap_or_default());
            unit.set_visible(ap.is_some());
            // Easter egg: at 13:37 the clock admits it's leet.
            place.set_label(&if local.hour() == 13 && local.minute() == 37 { t("13:37 · leet 😎").to_string() } else { tz::city_name(&tz::local_id()) });
            set_fraction(if s.show_seconds { local.second() as f64 / 60.0 } else { local.minute() as f64 / 60.0 });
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
    let fill = gently(fill);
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
    let mut last_min = -1;
    let _ = crate::ui::widgets::every_while_mapped(&root, std::time::Duration::from_millis(1000), move || {
        tick();
        // The cities' times move on each minute.
        let m = tz::local_at(now_ms()).minute();
        if m != last_min {
            last_min = m;
            fill();
        }
        true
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
        format!("{:+}\u{a0}h", diff_min / 60)
    } else {
        format!("{:+}\u{a0}h\u{a0}{:02}", diff_min / 60, (diff_min % 60).abs())
    };
    // (Up to three lines, so that a long city name can be read.)
    let name = gtk::Label::builder().label(tz::city_name(id)).xalign(0.0).hexpand(true).valign(gtk::Align::Center).wrap(true).wrap_mode(gtk::pango::WrapMode::WordChar).lines(3).ellipsize(gtk::pango::EllipsizeMode::End).css_classes(["heading"]).build();
    // Wraps instead of widening the card ("Aujourd'hui · +10 h" with a 12-hour clock).
    // (At large text on two lines, in the narrower letters: "Aujourd'hui" broke in two beside the time.)
    let large = crate::ui::ringing::large();
    let when = gtk::Label::builder().label(format!("{day}{}{diff}", if large { "\n" } else { " · " })).xalign(0.0).hexpand(true).valign(gtk::Align::Center).wrap(true).wrap_mode(gtk::pango::WrapMode::WordChar).css_classes([if large { "caption" } else { "mono" }, "dim-label"]).build();
    let time = gtk::Label::builder().label(tz::clock_text(there.hour(), there.minute())).css_classes(["readout", "city-time"]).valign(gtk::Align::Center).build();
    let id2 = id.to_string();
    let del = square_button("user-trash-symbolic", t("Remove city"), move || {
        let id3 = id2.clone();
        store::update(|d| d.cities.retain(|c| *c != id3));
    });
    del.add_css_class("small");
    if large {
        // The time under the name: beside it "New York" was only "New …".
        // (As wide as the day beside it leaves, the page's and the card's edges off: "Aujourd'hui" stays one word.)
        let word = gtk::Label::builder().label(day).css_classes(["caption"]).build();
        fit_time(&time, 82 + word.measure(gtk::Orientation::Horizontal, -1).1);
        let c = vbox(4);
        c.add_css_class("ctrl-card");
        for (one, two) in [(name.upcast::<gtk::Widget>(), del.upcast::<gtk::Widget>()), (when.upcast(), time.upcast())] {
            let line = hbox(8);
            line.append(&one);
            line.append(&two);
            c.append(&line);
        }
        return Some(c.upcast());
    }
    let c = hbox(8);
    c.add_css_class("ctrl-card");
    let left = vbox(2);
    left.set_hexpand(true);
    left.set_valign(gtk::Align::Center);
    left.append(&name);
    left.append(&when);
    c.append(&left);
    c.append(&time);
    c.append(&del);
    Some(c.upcast())
}

/// Every city the phone knows a time zone for, searchable by city, zone and offset.
pub fn city_picker(win: &Window) {
    let col = vbox(6);
    let search = gtk::SearchEntry::builder().placeholder_text(t("City or time zone")).margin_start(12).margin_end(12).margin_top(6).build();
    crate::ui::hint::fits(&search);
    search.update_property(&[gtk::accessible::Property::Label(t("Search a city or time zone"))]);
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
