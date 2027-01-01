// SPDX-License-Identifier: GPL-3.0-only
//! The Ctrl building blocks (Ctrl.kt, Ui.kt): grouped rows, switches, choices, cards, chips,
//! dialogs and bottom sheets, on libadwaita.

use std::rc::Rc;

use adw::prelude::*;
use gtk::glib;

use crate::i18n::t;

thread_local! {
    static AFTER_PRESS: std::cell::RefCell<Vec<std::rc::Weak<dyn Fn()>>> = const { std::cell::RefCell::new(vec![]) };
    static PRESSED: std::cell::Cell<Option<std::time::Instant>> = const { std::cell::Cell::new(None) };
}

/// Sees when a finger or a mouse button goes down on the window and up again, and takes nothing.
pub fn watch_press(win: &impl IsA<gtk::Widget>) {
    use gtk::gdk::EventType::*;
    let c = gtk::EventControllerLegacy::new();
    c.set_propagation_phase(gtk::PropagationPhase::Capture);
    c.connect_event(|_, e| {
        match e.event_type() {
            ButtonPress | TouchBegin => PRESSED.set(Some(std::time::Instant::now())),
            ButtonRelease | TouchEnd | TouchCancel => {
                PRESSED.set(None);
                draw_waiting();
            }
            _ => {}
        }
        glib::Propagation::Proceed
    });
    win.add_controller(c);
}

/// What waited for the finger, once the click itself is dealt with. (A switch slides over before it says so.)
fn draw_waiting() {
    glib::timeout_add_local_once(std::time::Duration::from_millis(300), || {
        for draw in AFTER_PRESS.with(|l| l.take()) {
            if let Some(draw) = draw.upgrade() {
                after_press(&draw);
            }
        }
    });
}

/// Runs `draw`, which makes a page's cards anew: now, or as soon as no finger is down.
/// (The button under the finger would go with its card: that tap did nothing.)
fn after_press(draw: &Rc<dyn Fn()>) {
    // (A finger that never went up, as far as the window saw, doesn't hold the page for longer than 15 s.)
    if !PRESSED.get().is_some_and(|t| t.elapsed().as_secs() < 15) {
        return draw();
    }
    let draw = Rc::downgrade(draw);
    AFTER_PRESS.with(|l| {
        let mut l = l.borrow_mut();
        if !l.iter().any(|d| d.ptr_eq(&draw)) {
            l.push(draw);
        }
    });
}

/// `draw` as [after_press] runs it.
pub fn gently(draw: Rc<dyn Fn()>) -> Rc<dyn Fn()> {
    Rc::new(move || after_press(&draw))
}

/// The window `w` is in is covered by another app (or the screen is off): the compositor has
/// stopped asking it for pictures.
fn suspended(w: &gtk::Widget) -> bool {
    use gtk::gdk::prelude::ToplevelExt;
    w.native().and_then(|n| n.surface()).and_then(|s| s.downcast::<gtk::gdk::Toplevel>().ok()).is_some_and(|t| t.state().contains(gtk::gdk::ToplevelState::SUSPENDED))
}

/// Runs `f` every `every` while `w` is on screen (mapped, and its window not covered by another
/// app) and `f` returns true: a hidden tab, a closed window, ClockCtrl behind another app or a
/// stopped stopwatch costs no wake-ups. The returned function starts it again (when something
/// changed that needs ticking, e.g. the stopwatch started).
pub fn every_while_mapped(w: &impl IsA<gtk::Widget>, every: std::time::Duration, f: impl FnMut() -> bool + 'static) -> Rc<dyn Fn()> {
    let f = Rc::new(std::cell::RefCell::new(f));
    let src: Rc<std::cell::RefCell<Option<glib::SourceId>>> = Rc::default();
    let weak = w.as_ref().downgrade();
    let start: Rc<dyn Fn()> = {
        let src = src.clone();
        let f = f.clone();
        Rc::new(move || {
            if src.borrow().is_some() || !weak.upgrade().is_some_and(|w| w.is_mapped() && !suspended(&w)) {
                return;
            }
            let (f, s2, w2) = (f.clone(), src.clone(), weak.clone());
            let id = glib::timeout_add_local(every, move || {
                // Behind another app: nothing to show; it starts again when the window is back.
                let keep = !w2.upgrade().is_some_and(|w| suspended(&w)) && f.try_borrow_mut().map(|mut f| f()).unwrap_or(true);
                if keep {
                    glib::ControlFlow::Continue
                } else {
                    s2.replace(None);
                    glib::ControlFlow::Break
                }
            });
            src.replace(Some(id));
        })
    };
    // The window's state, followed while `w` is mapped.
    let watch: Rc<std::cell::RefCell<Option<(gtk::gdk::Toplevel, glib::SignalHandlerId)>>> = Rc::default();
    let w3 = watch.clone();
    w.connect_unmap(move |_| {
        let id = src.borrow_mut().take();
        if let Some(id) = id {
            id.remove();
        }
        if let Some((top, id)) = w3.borrow_mut().take() {
            top.disconnect(id);
        }
    });
    let follow: Rc<dyn Fn(&gtk::Widget)> = {
        let (start, f) = (start.clone(), f.clone());
        Rc::new(move |w: &gtk::Widget| {
            start();
            if watch.borrow().is_some() {
                return;
            }
            let Some(top) = w.native().and_then(|n| n.surface()).and_then(|s| s.downcast::<gtk::gdk::Toplevel>().ok()) else { return };
            let (start, f) = (start.clone(), f.clone());
            let was = std::cell::Cell::new(top.state().contains(gtk::gdk::ToplevelState::SUSPENDED));
            use gtk::gdk::prelude::ToplevelExt;
            let id = top.connect_state_notify(move |t| {
                let now = t.state().contains(gtk::gdk::ToplevelState::SUSPENDED);
                if was.replace(now) && !now {
                    // Back in front: right at once, then on time again.
                    let keep = f.try_borrow_mut().map(|mut f| f()).unwrap_or(true);
                    if keep {
                        start();
                    }
                }
            });
            watch.replace(Some((top, id)));
        })
    };
    let f2 = follow.clone();
    w.connect_map(move |w| f2(w.upcast_ref()));
    if w.as_ref().is_mapped() {
        follow(w.as_ref());
    }
    start
}

pub fn label(text: &str, classes: &[&str]) -> gtk::Label {
    let l = gtk::Label::builder().label(text).wrap(true).wrap_mode(gtk::pango::WrapMode::WordChar).xalign(0.0).build();
    for c in classes {
        l.add_css_class(c);
    }
    l
}

pub fn vbox(spacing: i32) -> gtk::Box {
    gtk::Box::new(gtk::Orientation::Vertical, spacing)
}

pub fn hbox(spacing: i32) -> gtk::Box {
    gtk::Box::new(gtk::Orientation::Horizontal, spacing)
}

/// The width there is for `w`: its window's, or the screen's when the window has grown past it with its content
/// (the ringing page). 0: not known yet.
fn room_for(w: &impl IsA<gtk::Widget>) -> i32 {
    let Some(root) = w.root() else { return 0 };
    let screen = root.surface().and_then(|s| s.display().monitor_at_surface(&s)).map_or(0, |m| m.geometry().width());
    if screen > 0 { root.width().min(screen) } else { root.width() }
}

/// Runs `f` with the width of `w`'s window each time `w` comes on screen or the window's width changes (fit.rs).
pub fn when_sized<W: IsA<gtk::Widget>>(w: &W, f: impl Fn(&W, i32) + 'static) {
    let f = Rc::new(f);
    crate::ui::fit::when_sized(w, move |w, width| {
        f(w, width);
        // (Once more at the next frame: a style class that came or went just before counts from then on.)
        let f = f.clone();
        w.add_tick_callback(move |w, _| {
            f(w, width);
            glib::ControlFlow::Break
        });
    });
}

/// Runs `f` now and each time the phone is turned: true when it lies on its side (a wide, low screen).
pub fn on_turn<W: IsA<gtk::Widget>>(w: &W, f: impl Fn(&W, bool) + 'static) {
    let Some(m) = WidgetExt::display(w).monitors().item(0).and_downcast::<gtk::gdk::Monitor>() else {
        f(w, false);
        return;
    };
    let weak = w.downgrade();
    let turned = move |m: &gtk::gdk::Monitor| {
        if let Some(w) = weak.upgrade() {
            let g = m.geometry();
            f(&w, g.width() > g.height() && g.height() < 560);
        }
    };
    turned(&m);
    let id = std::cell::Cell::new(Some(m.connect_geometry_notify(turned)));
    w.connect_destroy(move |_| {
        if let Some(id) = id.take() {
            m.disconnect(id);
        }
    });
}

/// Under each other whatever the width (a page in columns, the phone on its side), or as [fit_row] finds.
pub fn stack_row(row: &gtk::Box, stacked: bool) {
    if stacked {
        row.add_css_class("stacked");
    } else {
        row.remove_css_class("stacked");
    }
    again(row);
}

/// Hidden and shown again: what looks at the room there is ([fit_row], [fit_time]) looks again.
pub fn again(w: &impl IsA<gtk::Widget>) {
    w.set_visible(false);
    w.set_visible(true);
}

/// The buttons of `row` go under each other when the window is too narrow for them side by side (large text,
/// long words): the page was wider than the screen then. [outer]: the margins around the row, left and right together.
pub fn fit_row(row: &gtk::Box, outer: i32) {
    when_sized(row, move |r, width| {
        r.set_orientation(gtk::Orientation::Horizontal);
        if r.has_css_class("stacked") || r.measure(gtk::Orientation::Horizontal, -1).0 > width - outer {
            r.set_orientation(gtk::Orientation::Vertical);
        }
    });
}

/// A big time gets smaller when the window is too narrow for it (large text). [outer]: as in [fit_row].
pub fn fit_time(l: &gtk::Label, outer: i32) {
    fn fit(l: &gtk::Label, room: i32) {
        l.set_attributes(None);
        let min = l.measure(gtk::Orientation::Horizontal, -1).0;
        if min > room && room > 0 {
            let small = gtk::pango::AttrList::new();
            small.insert(gtk::pango::AttrFloat::new_scale(room as f64 / min as f64 * 0.97));
            l.set_attributes(Some(&small));
        }
    }
    // (On its side the ringing pages have two columns.)
    let room = move |l: &gtk::Label, width: i32| if l.has_css_class("half") { width / 2 - outer } else { width - outer };
    when_sized(l, move |l, width| fit(l, room(l, width)));
    // (The digits are all as wide as each other, so only another number of them asks for a new look.)
    let count = std::cell::Cell::new(l.label().chars().count());
    l.connect_label_notify(move |l| {
        if count.replace(l.label().chars().count()) != l.label().chars().count() {
            let width = room_for(l);
            if width > 0 {
                fit(l, room(l, width));
            }
        }
    });
}

/// A page's scrolling column, clamped to a readable width, with room for the tab bar.
pub fn scrolled(child: &impl IsA<gtk::Widget>) -> gtk::ScrolledWindow {
    let clamp = adw::Clamp::builder().maximum_size(640).child(child).build();
    gtk::ScrolledWindow::builder().hscrollbar_policy(gtk::PolicyType::Never).vexpand(true).child(&clamp).build()
}

pub fn column() -> gtk::Box {
    let b = vbox(12);
    b.set_margin_start(20);
    b.set_margin_end(20);
    b.set_margin_top(8);
    b.set_margin_bottom(24);
    b
}

pub fn clear(b: &gtk::Box) {
    while let Some(c) = b.first_child() {
        b.remove(&c);
        // Rebuilt content goes for good once it isn't put back (its closures hold it, release.rs).
        crate::ui::release::removed(&c);
    }
}

/// A long heading goes over two lines (GTK's own cuts it off with "…").
fn wrap_title(w: &gtk::Widget) {
    let mut c = w.first_child();
    while let Some(ch) = c {
        match ch.downcast_ref::<gtk::Label>() {
            Some(l) if l.has_css_class("heading") => {
                l.set_ellipsize(gtk::pango::EllipsizeMode::None);
                l.set_wrap(true);
                l.set_wrap_mode(gtk::pango::WrapMode::WordChar);
            }
            Some(_) => {}
            None => wrap_title(&ch),
        }
        c = ch.next_sibling();
    }
}

/// Smaller letters when the widest word of `l` is wider than `room`.
pub fn word_fits(l: &gtk::Label, room: i32) {
    l.set_attributes(None);
    l.set_wrap_mode(gtk::pango::WrapMode::Word);
    let mut scale = 1.0;
    for _ in 0..3 {
        let word = l.measure(gtk::Orientation::Horizontal, -1).0;
        if word <= room || room <= 0 {
            break;
        }
        scale = f64::max(scale * room as f64 / word as f64 * 0.98, 0.65);
        let small = gtk::pango::AttrList::new();
        small.insert(gtk::pango::AttrFloat::new_scale(scale));
        l.set_attributes(Some(&small));
    }
    l.set_wrap_mode(gtk::pango::WrapMode::WordChar);
}

/// The name in the tab bar's pill: smaller letters when the bar, with the icons beside it, would be wider than the window.
pub fn tab_fits(bar: &gtk::Box, name: &gtk::Label) {
    let bar = bar.downgrade();
    crate::ui::fit::when_sized(name, move |l, width| {
        let Some(bar) = bar.upgrade() else { return };
        l.set_attributes(None);
        l.set_ellipsize(gtk::pango::EllipsizeMode::None);
        let wide = |w: &gtk::Widget| w.measure(gtk::Orientation::Horizontal, -1).0;
        word_fits(l, width - 52 - (wide(bar.upcast_ref()) - wide(l.upcast_ref())));
        l.set_ellipsize(gtk::pango::EllipsizeMode::End);
    });
}

pub fn group(title: Option<&str>, footer: Option<&str>) -> adw::PreferencesGroup {
    let g = adw::PreferencesGroup::new();
    if let Some(t) = title {
        // SectionLabel: mono, upper case, in the muted tone.
        g.set_title(&glib::markup_escape_text(&t.to_uppercase()));
        wrap_title(g.upcast_ref());
    }
    g.add_css_class("ctrl-group");
    if let Some(f) = footer {
        let l = label(f, &["dim-label", "caption"]);
        l.set_margin_top(8);
        l.set_margin_start(6);
        l.set_margin_end(6);
        g.add(&l);
    }
    g
}

/// A row's icon in its small rounded tile (GroupRow: 36dp, 12dp corners, the raised tone).
pub fn row_tile(name: &str) -> gtk::Image {
    let i = gtk::Image::from_icon_name(name);
    i.add_css_class("row-tile");
    i.set_valign(gtk::Align::Center);
    i
}

fn row_icon(row: &adw::ActionRow, name: Option<&str>, class: Option<&str>) {
    if let Some(n) = name {
        let i = row_tile(n);
        if let Some(c) = class {
            i.add_css_class(c);
        }
        row.add_prefix(&i);
    }
}

/// A row: title, subtitle, optional icon; [on] makes it tappable (with a chevron when [chevron]).
pub fn row(title: &str, subtitle: Option<&str>, icon_name: Option<&str>) -> adw::ActionRow {
    let r = adw::ActionRow::builder().title(glib::markup_escape_text(title)).use_markup(true).build();
    r.set_title_lines(0);
    if let Some(s) = subtitle.filter(|s| !s.is_empty()) {
        r.set_subtitle(&glib::markup_escape_text(s));
        r.set_subtitle_lines(0);
    }
    row_icon(&r, icon_name, None);
    r
}

pub fn nav_row(title: &str, subtitle: Option<&str>, icon_name: Option<&str>, on: impl Fn() + 'static) -> adw::ActionRow {
    let r = row(title, subtitle, icon_name);
    r.set_activatable(true);
    r.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
    r.connect_activated(move |_| on());
    r
}

pub fn action_row(title: &str, subtitle: Option<&str>, icon_name: Option<&str>, on: impl Fn() + 'static) -> adw::ActionRow {
    let r = row(title, subtitle, icon_name);
    r.set_activatable(true);
    r.connect_activated(move |_| on());
    r
}

/// A switch row that only calls [on] when the user flips it (not when set from code).
pub fn switch_row(title: &str, subtitle: Option<&str>, icon_name: Option<&str>, active: bool, on: impl Fn(bool) + 'static) -> adw::SwitchRow {
    let r = adw::SwitchRow::builder().title(glib::markup_escape_text(title)).active(active).build();
    r.set_title_lines(0);
    if let Some(s) = subtitle.filter(|s| !s.is_empty()) {
        r.set_subtitle(&glib::markup_escape_text(s));
        r.set_subtitle_lines(0);
    }
    if let Some(n) = icon_name {
        r.add_prefix(&row_tile(n));
    }
    r.connect_active_notify(move |r| {
        if r.widget_name() != "quiet" {
            // A light tick when flipped, like the system switches (islandToggle).
            crate::app::feedback(if r.is_active() { crate::haptic::ON } else { crate::haptic::OFF });
            on(r.is_active());
        }
    });
    r
}

pub fn flat(text: &str, on: impl Fn(&gtk::Button) + 'static) -> gtk::Button {
    let b = gtk::Button::builder().label(text).css_classes(["flat"]).build();
    b.connect_clicked(on);
    b
}

/// The buttons of a question show their whole text, on two lines when it's long in large text.
pub fn whole_buttons(w: &gtk::Widget) {
    if let Some(l) = w.downcast_ref::<gtk::Button>().and_then(|b| b.child()).and_downcast::<gtk::Label>() {
        l.set_ellipsize(gtk::pango::EllipsizeMode::None);
        l.set_wrap(true);
        l.set_justify(gtk::Justification::Center);
        // (The dialog counts with one line: the room for a second one is asked for when its width is known.)
        l.add_tick_callback(|l, _| {
            if l.width() == 0 {
                return gtk::glib::ControlFlow::Continue;
            }
            l.set_height_request(l.measure(gtk::Orientation::Vertical, l.width()).1);
            gtk::glib::ControlFlow::Break
        });
        return;
    }
    let mut c = w.first_child();
    while let Some(ch) = c {
        whole_buttons(&ch);
        c = ch.next_sibling();
    }
}

/// A confirmation dialog (ConfirmDialog in Ui.kt).
pub fn confirm(parent: &impl IsA<gtk::Widget>, title: &str, body: &str, confirm_label: &str, danger: bool, on: impl Fn() + 'static) {
    let d = adw::AlertDialog::new(Some(title), Some(body));
    d.add_responses(&[("cancel", t("Cancel")), ("ok", confirm_label)]);
    d.connect_map(|d| whole_buttons(d.upcast_ref()));
    d.set_response_appearance("ok", if danger { adw::ResponseAppearance::Destructive } else { adw::ResponseAppearance::Suggested });
    d.set_default_response(Some("cancel"));
    d.connect_response(None, move |_, r| {
        if r == "ok" {
            on();
        }
    });
    d.present(Some(parent));
    auto_respond(&d);
}

/// Opens a link in the browser (doesn't count as leaving for the app lock).
pub fn open_uri(parent: &impl IsA<gtk::Window>, uri: &str) {
    crate::data::lock::expect_return();
    gtk::UriLauncher::new(uri).launch(Some(parent), gtk::gio::Cancellable::NONE, |_| {});
}

pub fn copy(text: &str) {
    // ClockCtrl keeps running in the background, so the copied text stays available.
    if let Some(d) = gtk::gdk::Display::default() {
        d.clipboard().set_text(text);
    }
}

/// For checking flows on a device: CLOCKCTRL_AUTO=ok answers the next dialog with "ok" after 3 seconds.
pub fn auto_respond(d: &adw::AlertDialog) {
    if crate::test_env("CLOCKCTRL_AUTO").as_deref() != Ok("ok") {
        return;
    }
    unsafe { std::env::remove_var("CLOCKCTRL_AUTO") };
    let d = d.clone();
    glib::timeout_add_local_once(std::time::Duration::from_secs(3), move || {
        d.emit_by_name::<()>("response", &[&"ok"]);
        d.close();
    });
}

// ---------- Ctrl pieces ----------

/// A big message in the middle of a page (MessageView): an icon tile, a title, a body and an
/// optional button.
pub fn message_view(icon_name: &str, title: &str, body: Option<&str>, action: Option<(&str, Box<dyn Fn()>)>) -> gtk::Box {
    let b = vbox(12);
    b.set_valign(gtk::Align::Center);
    b.set_halign(gtk::Align::Center);
    b.set_vexpand(true);
    b.set_margin_top(32);
    b.set_margin_bottom(32);
    b.set_margin_start(32);
    b.set_margin_end(32);
    let tile = gtk::Box::builder().css_classes(["message-tile"]).halign(gtk::Align::Center).build();
    let i = icon(icon_name, 30, &["dim-label"]);
    i.set_hexpand(true);
    tile.append(&i);
    b.append(&tile);
    let tl = gtk::Label::builder().label(title).wrap(true).justify(gtk::Justification::Center).max_width_chars(28).css_classes(["title-3"]).build();
    tl.set_margin_top(4);
    b.append(&tl);
    if let Some(body) = body {
        b.append(&gtk::Label::builder().label(body).wrap(true).justify(gtk::Justification::Center).max_width_chars(36).css_classes(["dim-label"]).build());
    }
    if let Some((l, on)) = action {
        let btn = gtk::Button::builder().label(l).css_classes(["pill", "suggested-action"]).halign(gtk::Align::Center).build();
        crate::ui::fit::button(&btn);
        btn.connect_clicked(move |_| on());
        b.append(&btn);
    }
    b
}

/// Picks one of [options] in a bottom sheet (ChoiceSheet); the current one has a check mark.
pub fn choice_sheet<T: Clone + PartialEq + 'static>(parent: &impl IsA<gtk::Widget>, title: &str, options: Vec<(T, String)>, selected: Option<T>, on: impl Fn(T) + 'static) -> adw::Dialog {
    let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).css_classes(["boxed-list"]).margin_start(12).margin_end(12).margin_bottom(16).build();
    let d = adw::Dialog::builder().content_width(480).title(title).build();
    let tv = adw::ToolbarView::new();
    tv.add_top_bar(&adw::HeaderBar::new());
    let sc = gtk::ScrolledWindow::builder().hscrollbar_policy(gtk::PolicyType::Never).propagate_natural_height(true).max_content_height(560).child(&list).build();
    tv.set_content(Some(&sc));
    d.set_child(Some(&tv));
    let on = Rc::new(on);
    for (v, name) in options {
        let r = adw::ActionRow::builder().title(glib::markup_escape_text(&name)).activatable(true).build();
        r.set_title_lines(0);
        if selected.as_ref() == Some(&v) {
            r.add_suffix(&gtk::Image::from_icon_name("object-select-symbolic"));
        }
        let (d2, on) = (d.clone(), on.clone());
        r.connect_activated(move |_| {
            d2.close();
            on(v.clone());
        });
        list.append(&r);
    }
    d.present(Some(parent));
    d
}

/// A small, bold, spaced label above a group of things (CtrlLabel).
pub fn ctrl_label(text: &str) -> gtk::Label {
    let l = gtk::Label::builder().label(text.to_uppercase()).xalign(0.0).css_classes(["ctrl-label"]).build();
    l.set_wrap(true);
    l
}

pub fn icon(name: &str, size: i32, classes: &[&str]) -> gtk::Image {
    let i = gtk::Image::from_icon_name(name);
    i.set_pixel_size(size);
    for c in classes {
        i.add_css_class(c);
    }
    i
}

/// A square icon button (CtrlSquareButton): 44 px, a hairline border, a tooltip.
pub fn square_button(icon_name: &str, tooltip: &str, on: impl Fn() + 'static) -> gtk::Button {
    let b = gtk::Button::builder().icon_name(icon_name).tooltip_text(tooltip).css_classes(["square-button"]).valign(gtk::Align::Center).build();
    b.update_property(&[gtk::accessible::Property::Label(tooltip)]);
    b.connect_clicked(move |_| on());
    b
}

/// A full-width button with an icon and a label: [accent] for the main action, else outlined.
pub fn wide_button(icon_name: &str, text: &str, accent: bool, on: impl Fn() + 'static) -> gtk::Button {
    let content = adw::ButtonContent::builder().icon_name(icon_name).label(text).build();
    let b = gtk::Button::builder().child(&content).css_classes([if accent { "accent-button" } else { "outline-button" }]).build();
    crate::ui::fit::button(&b);
    b.connect_clicked(move |_| on());
    b
}


/// A row that shows its current choice and picks another in a bottom sheet (GroupChoice).
pub fn choice_row<T: Clone + PartialEq + 'static>(parent: &impl IsA<gtk::Widget>, title: &str, icon_name: &str, options: Vec<(T, String)>, selected: T, fallback: Option<String>, on: impl Fn(T) + 'static) -> adw::ActionRow {
    let current = options.iter().find(|(v, _)| *v == selected).map(|(_, n)| n.clone()).or(fallback).unwrap_or_default();
    let (p, title2) = (parent.clone().upcast::<gtk::Widget>(), title.to_string());
    let on = Rc::new(on);
    nav_row(title, Some(&current), Some(icon_name), move || {
        let on = on.clone();
        choice_sheet(&p, &title2, options.clone(), Some(selected.clone()), move |v| on(v));
    })
}

/// A pushed screen's top bar (ScreenTopBar): a 44 square back button with a thin edge, then the
/// title on the left, and actions on the right (pack_end).
/// The title of a top bar: up to three lines at large text, two else, then "…". A word that alone is wider than the room
/// the buttons leave gets smaller letters first, and breaks only when they'd be too small. `bar`: what stands in the bar.
pub fn title_fits(title: &gtk::Label, bar: &adw::HeaderBar) {
    fn fit(l: &gtk::Label, room: i32) {
        use gtk::pango::{AttrFloat, AttrList, EllipsizeMode, WrapMode};
        l.set_attributes(None);
        if room <= 0 {
            return;
        }
        l.set_lines(if gtk::Settings::default().is_some_and(|s| s.gtk_xft_dpi() > 98304) { 3 } else { 2 });
        l.set_ellipsize(EllipsizeMode::None);
        l.set_wrap_mode(WrapMode::Word);
        let mut scale = 1.0;
        for _ in 0..3 {
            let word = l.measure(gtk::Orientation::Horizontal, -1).0;
            if word <= room {
                break;
            }
            scale = f64::max(scale * room as f64 / word as f64 * 0.98, 0.65);
            let small = AttrList::new();
            small.insert(AttrFloat::new_scale(scale));
            l.set_attributes(Some(&small));
        }
        l.set_wrap_mode(WrapMode::WordChar);
        l.set_ellipsize(EllipsizeMode::End);
    }
    // (The bar's own padding, and the gaps between what stands in it.)
    fn beside(l: &gtk::Label, bar: &adw::HeaderBar) -> i32 {
        fn walk(w: &gtk::Widget, title: &gtk::Widget) -> i32 {
            if w == title || !w.is_visible() {
                return 0;
            }
            if w.is::<gtk::Button>() || w.is::<gtk::MenuButton>() {
                return w.measure(gtk::Orientation::Horizontal, -1).1 + 7;
            }
            let (mut sum, mut c) = (0, w.first_child());
            while let Some(x) = c {
                sum += walk(&x, title);
                c = x.next_sibling();
            }
            sum
        }
        walk(bar.upcast_ref(), l.upcast_ref()) + 40
    }
    let b = bar.downgrade();
    let again = move |l: &gtk::Label, width: i32| {
        if let Some(b) = b.upgrade().filter(|_| width > 0) {
            fit(l, width - beside(l, &b));
        }
    };
    let b2 = again.clone();
    crate::ui::fit::when_sized(title, move |l, width| again(l, width));
    title.connect_label_notify(move |l| {
        if l.is_mapped() {
            b2(l, l.root().map_or(0, |r| r.width()));
        }
    });
}

#[derive(Clone)]
pub struct BackBar {
    pub hb: adw::HeaderBar,
    title: gtk::Label,
}

impl BackBar {
    /// [on_back]: None goes back a page (navigation.pop).
    pub fn new(title: &str, on_back: Option<Box<dyn Fn()>>) -> BackBar {
        Self::with_icon(title, "go-previous-symbolic", t("Back"), on_back)
    }

    pub fn with_icon(title: &str, icon_name: &str, tooltip: &str, on_back: Option<Box<dyn Fn()>>) -> BackBar {
        let hb = adw::HeaderBar::builder().show_back_button(false).show_start_title_buttons(false).show_end_title_buttons(false).css_classes(["ctrl-backbar"]).build();
        hb.set_title_widget(Some(&gtk::Box::new(gtk::Orientation::Horizontal, 0)));
        let back = gtk::Button::builder().icon_name(icon_name).tooltip_text(tooltip).css_classes(["square-button"]).valign(gtk::Align::Center).build();
        back.update_property(&[gtk::accessible::Property::Label(tooltip)]);
        match on_back {
            Some(f) => {
                back.connect_clicked(move |_| f());
            }
            None => back.set_action_name(Some("navigation.pop")),
        }
        hb.pack_start(&back);
        let tl = gtk::Label::builder().label(title).xalign(0.0).wrap(true).wrap_mode(gtk::pango::WrapMode::WordChar).natural_wrap_mode(gtk::NaturalWrapMode::None).lines(2).ellipsize(gtk::pango::EllipsizeMode::End).valign(gtk::Align::Center).css_classes(["back-title"]).build();
        hb.pack_start(&tl);
        title_fits(&tl, &hb);
        let me = BackBar { hb, title: tl };
        me.set_title(title);
        me
    }

    pub fn set_title(&self, text: &str) {
        self.title.set_label(text);
        self.title.set_visible(!text.is_empty());
    }

    pub fn pack_end(&self, w: &impl IsA<gtk::Widget>) {
        self.hb.pack_end(w);
    }
}

/// A sub-page with the Ctrl top bar.
pub fn sub_page(title: &str, tag: &str, child: &impl IsA<gtk::Widget>) -> adw::NavigationPage {
    let tv = adw::ToolbarView::new();
    tv.add_top_bar(&BackBar::new(title, None).hb);
    tv.set_content(Some(child));
    adw::NavigationPage::builder().title(title).name(tag).child(&tv).build()
}

/// A warning on a page (WarningCard): an icon and a sentence; tapping it fixes the problem.
pub fn warning_card(text: &str, icon_name: &str, on: impl Fn() + 'static) -> gtk::Button {
    let h = hbox(12);
    h.append(&icon(icon_name, 20, &["warning-icon"]));
    let l = label(text, &[]);
    l.set_hexpand(true);
    h.append(&l);
    let b = gtk::Button::builder().child(&h).css_classes(["warning-card"]).build();
    b.connect_clicked(move |_| on());
    b
}

/// A text entry dialog (NameDialog).
pub fn name_dialog(parent: &impl IsA<gtk::Widget>, title: &str, value: &str, max: usize, on: impl Fn(String) + 'static) {
    let d = adw::AlertDialog::new(Some(title), None);
    let e = gtk::Entry::builder().text(value).activates_default(true).max_length(max as i32).build();
    d.set_extra_child(Some(&e));
    d.add_responses(&[("cancel", t("Cancel")), ("ok", t("Save"))]);
    d.connect_map(|d| whole_buttons(d.upcast_ref()));
    d.set_response_appearance("ok", adw::ResponseAppearance::Suggested);
    d.set_default_response(Some("ok"));
    d.set_close_response("cancel");
    let e2 = e.clone();
    d.connect_response(None, move |_, r| {
        if r == "ok" {
            on(e2.text().trim().to_string());
        }
    });
    d.present(Some(parent));
    e.grab_focus();
}
