// SPDX-License-Identifier: GPL-3.0-only
//! The ringing alarm or timer (AlarmActivity.kt, ChallengeUi.kt): a full-screen window of its
//! own, never behind the app lock, with Snooze and Dismiss (or +1 min and Stop). Volume keys that
//! reach it (Phosh keeps the phone's own) snooze an alarm or stop a timer. With "Solve a sum to
//! dismiss", Dismiss opens the sum.

use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;
use gtk::glib;

use crate::data::challenge::{Outcome, Session};
use crate::data::paths::now_ms;
use crate::data::tz;
use crate::events::{self, Event};
use crate::i18n::{f, plural, t};
use crate::svc::{ops, ring};
use crate::ui::widgets::*;

thread_local! {
    static WINDOW: RefCell<Option<adw::ApplicationWindow>> = const { RefCell::new(None) };
    /// The ring the sum is open for.
    static SOLVING: RefCell<Option<i64>> = const { RefCell::new(None) };
}

/// Shows (or refreshes) the ringing window.
pub fn present() {
    let Some(app) = crate::app::get() else { return };
    let w = WINDOW.with(|w| w.borrow().clone());
    let w = match w {
        Some(w) => w,
        None => {
            // It shows over the app lock too.
            let w = crate::ui::cover::own(|| adw::ApplicationWindow::builder().application(&app).title(t("Alarm")).default_width(400).default_height(800).build());
            crate::ui::calm::dialogs(&w);
            crate::ui::inview::pages(&w);
            w.add_css_class("ringing-window");
            let keys = gtk::EventControllerKey::new();
            keys.set_propagation_phase(gtk::PropagationPhase::Capture);
            keys.connect_key_pressed(|_, key, _, _| {
                use gtk::gdk::Key;
                if key == Key::AudioRaiseVolume || key == Key::AudioLowerVolume {
                    if let Some(r) = ring::current() {
                        if r.is_timer { ring::stop_timer(Some(r.id)) } else { ring::snooze() }
                        return glib::Propagation::Stop;
                    }
                }
                glib::Propagation::Proceed
            });
            w.add_controller(keys);
            w.connect_close_request(|_| {
                WINDOW.with(|x| x.replace(None));
                glib::Propagation::Proceed
            });
            events::on(Event::Ringing, &w, refresh);
            WINDOW.with(|x| x.replace(Some(w.clone())));
            w
        }
    };
    build(&w);
    w.fullscreen();
    w.present();
}

fn refresh() {
    if ring::current().is_some() {
        if let Some(w) = WINDOW.with(|w| w.borrow().clone()) {
            build(&w);
        }
        return;
    }
    // Stopped: the window goes (a moment later, in case another ring follows).
    glib::timeout_add_local_once(std::time::Duration::from_millis(300), || {
        if ring::current().is_none() {
            if let Some(w) = WINDOW.with(|w| w.borrow_mut().take()) {
                w.close();
            }
        }
    });
}

fn big(text: &str, icon_name: &str, accent: bool, on: impl Fn() + 'static) -> gtk::Button {
    let v = vbox(8);
    v.append(&icon(icon_name, 30, &[]));
    v.append(&gtk::Label::new(Some(text)));
    let b = gtk::Button::builder().child(&v).css_classes(["ring-button", if accent { "accent" } else { "plain" }]).hexpand(true).build();
    b.update_property(&[gtk::accessible::Property::Label(text)]);
    b.connect_clicked(move |_| on());
    b
}

fn build(w: &adw::ApplicationWindow) {
    let Some(r) = ring::current() else { return };
    // For checking on a device: CLOCKCTRL_RING_SUM=1 opens the sum right away.
    if crate::test_env_os("CLOCKCTRL_RING_SUM").is_some() && r.challenge > 0 {
        SOLVING.with(|s| s.replace(Some(r.started_at)));
    }
    if SOLVING.with(|s| *s.borrow()) == Some(r.started_at) && !r.is_timer && r.challenge > 0 {
        w.set_content(Some(&challenge_screen(&r)));
        return;
    }
    SOLVING.with(|s| s.replace(None));
    let col = vbox(0);
    col.add_css_class("ring-page");
    col.set_margin_start(20);
    col.set_margin_end(20);
    col.set_margin_top(24);
    col.set_margin_bottom(24);
    // What rings, and what to do about it: under each other, or side by side when the phone lies on its side.
    let (what, todo) = (vbox(0), vbox(0));
    what.set_vexpand(true);
    let top = gtk::Box::builder().vexpand(true).build();
    what.append(&top);
    let tile = gtk::Box::builder().css_classes(["ring-tile"]).halign(gtk::Align::Center).build();
    let i = icon(if r.is_timer { "clockctrl-timer-symbolic" } else { "alarm-symbolic" }, 40, &[]);
    i.set_hexpand(true);
    tile.append(&i);
    what.append(&tile);
    let time = gtk::Label::builder().css_classes(["hero-num", "ring-time"]).margin_top(24).build();
    fit_time(&time, 40);
    what.append(&time);
    let title = if r.label.is_empty() { if r.is_timer { t("Time's up") } else { t("Alarm") }.to_string() } else { r.label.clone() };
    what.append(&gtk::Label::builder().label(&title).css_classes(["title-2"]).wrap(true).wrap_mode(gtk::pango::WrapMode::WordChar).lines(3).ellipsize(gtk::pango::EllipsizeMode::End).justify(gtk::Justification::Center).margin_top(8).build());
    let since = gtk::Label::builder().css_classes(["mono", "dim-label"]).margin_top(6).visible(r.is_timer).build();
    what.append(&since);
    col.append(&what);
    let gap = gtk::Box::builder().vexpand(true).build();
    gap.set_size_request(-1, 40);
    col.append(&gap);
    let row = gtk::Box::builder().orientation(gtk::Orientation::Horizontal).spacing(14).homogeneous(true).build();
    fit_row(&row, 40);
    let id = r.id;
    if r.is_timer {
        row.append(&big(t("+1 min"), "clockctrl-timer-symbolic", false, move || ops::add_minute(id)));
        row.append(&big(t("Stop"), "clockctrl-timer-off-symbolic", true, move || ring::stop_timer(Some(id))));
    } else {
        row.append(&big(t("Snooze"), "clockctrl-snooze-symbolic", false, ring::snooze));
        let (challenge, started) = (r.challenge, r.started_at);
        row.append(&big(t("Dismiss"), "clockctrl-alarm-off-symbolic", true, move || {
            if challenge > 0 {
                SOLVING.with(|s| s.replace(Some(started)));
                if let Some(w) = WINDOW.with(|w| w.borrow().clone()) {
                    build(&w);
                }
            } else {
                ring::dismiss();
            }
        }));
    }
    todo.append(&adw::Clamp::builder().maximum_size(480).child(&row).build());
    let hint = gtk::Label::builder().label(t("Dismiss asks you to solve a sum. Snooze is one tap.")).css_classes(["caption", "dim-label"]).wrap(true).justify(gtk::Justification::Center).margin_top(10).build();
    let sum = !r.is_timer && r.challenge > 0;
    todo.append(&hint);
    col.append(&todo);
    {
        let (what, todo, top, tile, time, gap, row) = (what.clone(), todo.clone(), top.clone(), tile.clone(), time.clone(), gap.clone(), row.clone());
        on_turn(&col, move |col, low| {
            columns(col, &what, &gap, &todo, low);
            top.set_visible(!low);
            tile.set_visible(!low);
            hint.set_visible(sum && !(low && large()));
            half(&time, low);
            stack_row(&row, low);
        });
    }
    let tick = {
        let (time, since, started) = (time.clone(), since.clone(), r.started_at);
        move || {
            time.set_label(&tz::time_text(now_ms()));
            since.set_label(&f("{time} ago", &[("time", &tz::format_ms(now_ms() - started, false))]));
        }
    };
    tick();
    let weak = col.downgrade();
    glib::timeout_add_local(std::time::Duration::from_secs(1), move || {
        if weak.upgrade().is_none() {
            return glib::ControlFlow::Break;
        }
        tick();
        glib::ControlFlow::Continue
    });
    w.set_content(Some(&col));
}

/// The two halves of a page: under each other, or side by side when the phone lies on its side ([low]).
pub fn columns(col: &gtk::Box, what: &gtk::Box, gap: &gtk::Box, todo: &gtk::Box, low: bool) {
    col.set_orientation(if low { gtk::Orientation::Horizontal } else { gtk::Orientation::Vertical });
    col.set_homogeneous(low);
    col.set_spacing(if low { 24 } else { 0 });
    for (class, on) in [("low", low), ("low-large", low && large())] {
        if on {
            col.add_css_class(class);
        } else {
            col.remove_css_class(class);
        }
    }
    for h in [what, todo] {
        h.set_valign(if low { gtk::Align::Center } else { gtk::Align::Fill });
    }
    gap.set_visible(!low);
}

/// A big time in one of two columns ([fit_time] looks again).
pub fn half(time: &gtk::Label, low: bool) {
    if low {
        time.add_css_class("half");
    } else {
        time.remove_css_class("half");
    }
    again(time);
}

pub fn large() -> bool {
    gtk::Settings::default().is_some_and(|s| s.gtk_xft_dpi() > 135_000)
}

/// Large text: the page with the sum has everything on the screen at once, so what is big already grows less.
pub fn tight(col: &gtk::Box) {
    if large() {
        col.add_css_class("tight");
    }
}

/// The dismiss sum while the alarm keeps ringing.
fn challenge_screen(r: &ring::Ringing) -> gtk::Widget {
    let col = vbox(8);
    col.add_css_class("ring-page");
    tight(&col);
    col.set_margin_start(20);
    col.set_margin_end(20);
    col.set_margin_top(16);
    col.set_margin_bottom(16);
    let head = vbox(8);
    head.append(&gtk::Label::builder().label(tz::time_text(now_ms())).css_classes(["readout", "ring-time-small"]).build());
    // (Not in large text: a wrong answer's message needs the room, or it pushes "Snooze" off the screen.)
    if !large() {
        head.append(&gtk::Label::builder().label(if r.label.is_empty() { t("Alarm") } else { &r.label }).css_classes(["title-4", "dim-label"]).wrap(true).wrap_mode(gtk::pango::WrapMode::WordChar).lines(2).ellipsize(gtk::pango::EllipsizeMode::End).build());
    }
    col.append(&head);
    col.append(&challenge_panel(r.challenge, Rc::new(ring::dismiss)));
    let row = gtk::Box::builder().orientation(gtk::Orientation::Horizontal).spacing(14).homogeneous(true).margin_top(16).build();
    fit_row(&row, 40);
    row.append(&big(t("Back"), "go-previous-symbolic", false, || {
        SOLVING.with(|s| s.replace(None));
        if let Some(w) = WINDOW.with(|w| w.borrow().clone()) {
            build(&w);
        }
    }));
    row.append(&big(t("Snooze"), "clockctrl-snooze-symbolic", true, ring::snooze));
    if large() {
        // The icon beside the word.
        for b in std::iter::successors(row.first_child(), |x| x.next_sibling()) {
            if let Some(v) = b.downcast_ref::<gtk::Button>().and_then(|b| b.child()).and_downcast::<gtk::Box>() {
                v.set_orientation(gtk::Orientation::Horizontal);
                v.set_halign(gtk::Align::Center);
            }
        }
    }
    col.append(&row);
    let page = adw::Clamp::builder().maximum_size(480).child(&col).build();
    sideways(&page, &col, &head, Some(&row));
    scrolled(&page).upcast()
}

/// The page with a sum, the phone on its side: the sum, the keypad and the buttons beside each other, without the heading.
pub fn sideways(page: &adw::Clamp, col: &gtk::Box, head: &gtk::Box, row: Option<&gtk::Box>) {
    // (The scrolling column around it is as wide as the page asks.)
    fn wide(page: &adw::Clamp) {
        if let Some(c) = page.parent().and_downcast::<adw::Clamp>() {
            c.set_maximum_size(page.maximum_size().max(640));
        }
    }
    page.connect_map(wide);
    let (col, head, row) = (col.clone(), head.clone(), row.cloned());
    on_turn(page, move |page, low| {
        page.set_maximum_size(if low { 900 } else { 480 });
        wide(page);
        col.set_orientation(if low { gtk::Orientation::Horizontal } else { gtk::Orientation::Vertical });
        head.set_visible(!low);
        let last = row.as_ref().map(|r| r.clone().upcast::<gtk::Widget>()).or_else(|| col.last_child());
        if let Some(l) = last {
            l.set_valign(if low { gtk::Align::Center } else { gtk::Align::Fill });
            l.set_margin_top(if low { 0 } else { 16 });
            l.set_margin_start(if low { 8 } else { 0 });
            if low {
                l.add_css_class("side");
            } else {
                l.remove_css_class("side");
            }
        }
        if let Some(r) = &row {
            stack_row(r, low);
        }
    });
}

/// "Solve a sum to dismiss": the sum, the answer so far and a large keypad. Three wrong answers
/// bring a new sum. [on_solved] runs once the answer is right.
pub fn challenge_panel(level: i32, on_solved: Rc<dyn Fn()>) -> gtk::Widget {
    let session = Rc::new(RefCell::new(Session::new(level)));
    let typed = Rc::new(RefCell::new(String::new()));
    let page = vbox(10);
    let col = vbox(10);
    page.append(&col);
    col.append(&ctrl_label(t("Solve to dismiss")));
    let sum = gtk::Label::builder().css_classes(["readout", "challenge-sum"]).wrap(true).justify(gtk::Justification::Center).build();
    col.append(&sum);
    let answer = gtk::Label::builder().css_classes(["readout", "challenge-answer"]).build();
    col.append(&answer);
    let message = gtk::Label::builder().wrap(true).justify(gtk::Justification::Center).css_classes(["challenge-message"]).build();
    message.set_accessible_role(gtk::AccessibleRole::Alert);
    col.append(&message);
    let grid = gtk::Grid::builder().row_spacing(8).column_spacing(8).column_homogeneous(true).build();
    let ok = gtk::Button::builder().icon_name("object-select-symbolic").tooltip_text(t("Check answer")).css_classes(["pkey", "equals"]).build();
    let back = gtk::Button::builder().icon_name("clockctrl-backspace-symbolic").tooltip_text(t("Delete digit")).css_classes(["pkey"]).build();
    let show: Rc<dyn Fn()> = {
        let (session, typed, sum, answer, ok, back) = (session.clone(), typed.clone(), sum.clone(), answer.clone(), ok.clone(), back.clone());
        Rc::new(move || {
            let s = session.borrow().sum;
            sum.set_label(&format!("{} = ?", s.text()));
            let ty = typed.borrow();
            answer.set_label(if ty.is_empty() { "–" } else { &ty });
            answer.update_property(&[gtk::accessible::Property::Label(&if ty.is_empty() { t("Your answer: nothing typed yet").to_string() } else { f("Your answer: {answer}", &[("answer", &*ty)]) })]);
            ok.set_sensitive(!ty.is_empty());
            back.set_sensitive(!ty.is_empty());
        })
    };
    for (i, k) in ["1", "2", "3", "4", "5", "6", "7", "8", "9"].iter().enumerate() {
        let b = gtk::Button::builder().label(*k).css_classes(["pkey", "big"]).build();
        let (typed, show, k) = (typed.clone(), show.clone(), k.to_string());
        b.connect_clicked(move |_| {
            let mut ty = typed.borrow_mut();
            if ty.len() < crate::data::challenge::MAX_DIGITS {
                let next = format!("{ty}{k}");
                let trimmed = next.trim_start_matches('0');
                *ty = if trimmed.is_empty() { "0".into() } else { trimmed.into() };
            }
            drop(ty);
            show();
        });
        grid.attach(&b, (i % 3) as i32, (i / 3) as i32, 1, 1);
    }
    {
        let (typed, show) = (typed.clone(), show.clone());
        back.connect_clicked(move |_| {
            typed.borrow_mut().pop();
            show();
        });
    }
    let zero = gtk::Button::builder().label("0").css_classes(["pkey", "big"]).build();
    {
        let (typed, show) = (typed.clone(), show.clone());
        zero.connect_clicked(move |_| {
            let mut ty = typed.borrow_mut();
            if ty.len() < crate::data::challenge::MAX_DIGITS {
                let next = format!("{ty}0");
                let trimmed = next.trim_start_matches('0');
                *ty = if trimmed.is_empty() { "0".into() } else { trimmed.into() };
            }
            drop(ty);
            show();
        });
    }
    {
        let (session, typed, show, message) = (session.clone(), typed.clone(), show.clone(), message.clone());
        ok.connect_clicked(move |_| {
            let v = typed.borrow().parse::<i32>().ok();
            let res = session.borrow_mut().submit(v);
            typed.borrow_mut().clear();
            match res {
                Outcome::Correct => {
                    on_solved();
                    return;
                }
                Outcome::Wrong(left) => {
                    message.set_label(&plural(left as i64, "Not quite. {n} more try, then a new sum.", "Not quite. {n} more tries, then a new sum.", &[]));
                    message.add_css_class("error");
                }
                Outcome::NewSum => {
                    message.set_label(t("Here's a new sum."));
                    message.remove_css_class("error");
                }
            }
            show();
        });
    }
    grid.attach(&back, 0, 3, 1, 1);
    grid.attach(&zero, 1, 3, 1, 1);
    grid.attach(&ok, 2, 3, 1, 1);
    page.append(&grid);
    show();
    on_turn(&page, move |page, low| {
        page.set_orientation(if low { gtk::Orientation::Horizontal } else { gtk::Orientation::Vertical });
        page.set_hexpand(low);
        page.set_homogeneous(low);
        for h in [col.upcast_ref::<gtk::Widget>(), grid.upcast_ref()] {
            h.set_valign(if low { gtk::Align::Center } else { gtk::Align::Fill });
        }
    });
    page.upcast()
}
