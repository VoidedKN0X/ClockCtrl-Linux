// SPDX-License-Identifier: GPL-3.0-only
//! The tabs on the floating tab bar (AppRoot.kt): Alarms, Clock, Timer and Stopwatch. The
//! profile picture at the top right of every tab opens You (Settings and About).

use std::rc::Rc;

use adw::prelude::*;

use crate::i18n::t;
use crate::ui::widgets::*;
use crate::ui::window::Window;

/// The profile picture (ProfileButton), with the accent badge while the app lock is on.
pub fn profile_button(win: &Window) -> gtk::Widget {
    let b = gtk::Button::builder().icon_name("avatar-default-symbolic").css_classes(["profile-button"]).tooltip_text(t("You")).valign(gtk::Align::Center).build();
    let w = win.clone();
    b.connect_clicked(move |_| w.push(&crate::ui::you::page(&w)));
    let o = gtk::Overlay::new();
    o.set_child(Some(&b));
    // CtrlAvatar: a small accent square at the bottom right, edged in the background tone.
    let badge = gtk::Box::builder().css_classes(["profile-badge"]).halign(gtk::Align::End).valign(gtk::Align::End).can_target(false).visible(crate::data::lock::enabled()).build();
    o.add_overlay(&badge);
    let bd = badge.clone();
    crate::events::on(crate::events::Event::Settings, &o, move || bd.set_visible(crate::data::lock::enabled()));
    o.connect_map(move |_| badge.set_visible(crate::data::lock::enabled()));
    o.set_valign(gtk::Align::Center);
    o.upcast()
}

/// The top of a tab (TabTitle): the "ClockCtrl" wordmark with the tab's buttons and the profile
/// picture on its right, then an optional mono label (the next alarm) and the tab's title.
pub fn tab_title(win: &Window, title: &str, label: Option<&gtk::Label>, trailing: Option<&gtk::Widget>) -> gtk::Box {
    let col = vbox(0);
    col.add_css_class("tab-head");
    let top = hbox(10);
    top.set_size_request(-1, 44);
    let wm = gtk::Label::builder().label("ClockCtrl").xalign(0.0).hexpand(true).valign(gtk::Align::Center).css_classes(["wordmark"]).build();
    top.append(&wm);
    if let Some(tr) = trailing {
        tr.set_valign(gtk::Align::Center);
        top.append(tr);
    }
    top.append(&profile_button(win));
    col.append(&top);
    if let Some(l) = label {
        l.set_margin_top(2);
        col.append(l);
    }
    let tl = gtk::Label::builder().label(title).xalign(0.0).css_classes(["tab-title"]).wrap(true).lines(2).ellipsize(gtk::pango::EllipsizeMode::End).build();
    tl.set_margin_top(if label.is_some() { 6 } else { 2 });
    crate::ui::room::only_with(win.widget(), &tl);
    col.append(&tl);
    col
}

/// The tab buttons (CtrlBottomBar): the selected one is a soft pill of a deeper accent tone with its
/// icon and name, the others show just their icon; a light tick when the tab changes.
fn tab_buttons(stack: &adw::ViewStack, tabs: &[(&'static str, &'static str, &'static str)], bar: &gtk::Box) {
    let mut parts: Vec<(&'static str, gtk::Button, gtk::Label)> = vec![];
    for (name, title, icon_name) in tabs {
        let img = gtk::Image::from_icon_name(icon_name);
        img.set_pixel_size(20);
        let label = gtk::Label::builder().label(*title).css_classes(["ctrl-tab-label"]).ellipsize(gtk::pango::EllipsizeMode::End).build();
        let inner = hbox(8);
        inner.set_halign(gtk::Align::Center);
        inner.append(&img);
        inner.append(&label);
        let b = gtk::Button::builder().child(&inner).css_classes(["ctrl-tab"]).tooltip_text(*title).build();
        b.update_property(&[gtk::accessible::Property::Label(title)]);
        let (st, n) = (stack.clone(), *name);
        b.connect_clicked(move |_| {
            if st.visible_child_name().as_deref() != Some(n) {
                crate::app::feedback(crate::haptic::TOUCH);
            } else if let Some(page) = st.visible_child() {
                // The tab you are on: back to the top of its list.
                to_top(&page);
            }
            st.set_visible_child_name(n);
        });
        bar.append(&b);
        crate::ui::widgets::tab_fits(bar, &label);
        parts.push((name, b, label));
    }
    let update = move |st: &adw::ViewStack| {
        let cur = st.visible_child_name();
        for (name, b, label) in &parts {
            let sel = cur.as_deref() == Some(*name);
            if sel {
                b.add_css_class("selected");
            } else {
                b.remove_css_class("selected");
            }
            label.set_visible(sel);
            b.set_has_tooltip(!sel);
        }
    };
    update(stack);
    stack.connect_visible_child_name_notify(update);
}

pub fn page(win: &Window) -> adw::NavigationPage {
    let stack = adw::ViewStack::new();
    // As wide as the tab on screen, not as the widest one: at large text a hidden tab made every page too wide.
    stack.set_hhomogeneous(false);
    stack.set_vhomogeneous(false);
    let tabs: [(&'static str, &'static str, &'static str); 4] = [
        ("alarms", t("Alarms"), "alarm-symbolic"),
        ("clock", t("Clock"), "clockctrl-public-symbolic"),
        ("timer", t("Timer"), "clockctrl-timer-symbolic"),
        ("stopwatch", t("Stopwatch"), "clockctrl-timelapse-symbolic"),
    ];
    for (name, title, icon) in tabs {
        let content: gtk::Widget = match name {
            "alarms" => crate::ui::alarms::view(win),
            "clock" => crate::ui::clock::view(win),
            "timer" => crate::ui::timer::view(win),
            _ => crate::ui::stopwatch::view(win),
        };
        stack.add_titled_with_icon(&content, Some(name), title, icon);
    }
    // Phones: the floating pill at the bottom, only as wide as its tabs, in the see-through bar tone.
    let bar = hbox(2);
    bar.add_css_class("ctrl-tabbar");
    bar.set_halign(gtk::Align::Center);
    bar.set_valign(gtk::Align::End);
    tab_buttons(&stack, &tabs, &bar);
    let overlay = gtk::Overlay::new();
    overlay.set_child(Some(&stack));
    // It floats over the page with the page blurred behind it (blurbar.rs): Island.kt's islandBar blurs
    // 44 dp (blurbar's default) under its 42% bar tone.
    let bar_blur = crate::ui::blurbar::BlurBar::new(&bar, &stack, 999.0, false);
    bar_blur.set_halign(gtk::Align::Center);
    bar_blur.set_valign(gtk::Align::End);
    overlay.add_overlay(&bar_blur);
    crate::ui::room::bar(win.widget(), &bar_blur);
    // CLOCKCTRL_TEST_FRAMES=12: after 12 s, scrolls the visible list for 4 s and prints the frame times.
    // CLOCKCTRL_WIDTHS=1: after 3 s, prints the widgets that need more width than the window has.
    #[cfg(feature = "testhooks")]
    if crate::test_env("CLOCKCTRL_WIDTHS").is_ok() {
        let s = stack.clone();
        gtk::glib::timeout_add_seconds_local_once(3, move || {
            fn walk(w: &gtk::Widget, max: i32, depth: usize) {
                let (min, _, _, _) = w.measure(gtk::Orientation::Horizontal, -1);
                if min > max {
                    let text = w.downcast_ref::<gtk::Label>().map(|l| l.label().to_string()).unwrap_or_default();
                    eprintln!("WIDTHS {}{} {:?} min={min} {text}", "  ".repeat(depth), w.type_().name(), w.css_classes());
                }
                let mut c = w.first_child();
                while let Some(ch) = c {
                    walk(&ch, max, depth + 1);
                    c = ch.next_sibling();
                }
            }
            if let Some(root) = s.root() {
                walk(root.upcast_ref(), 332, 0);
            }
        });
    }
    #[cfg(feature = "testhooks")]
    if crate::data::paths::test_dir().is_some() {
        crate::ui::frametest::schedule(&stack, "CLOCKCTRL_TEST_FRAMES");
    }
    // Tablets and landscape: the tabs move to a rail on the left (Android's NavigationRail).
    let rail = vbox(6);
    rail.add_css_class("ctrl-rail");
    rail.set_valign(gtk::Align::End);
    tab_buttons(&stack, &tabs, &rail);
    // (It scrolls in a window that is lower than its four tabs.)
    let rail = gtk::ScrolledWindow::builder().hscrollbar_policy(gtk::PolicyType::Never).propagate_natural_width(true).propagate_natural_height(true).child(&rail).visible(false).build();
    let root = hbox(0);
    root.append(&rail);
    overlay.set_hexpand(true);
    root.append(&overlay);
    let wide = adw::Breakpoint::new(adw::BreakpointCondition::new_length(adw::BreakpointConditionLengthType::MinWidth, 600.0, adw::LengthUnit::Sp));
    wide.add_setter(&bar_blur, "visible", Some(&false.to_value()));
    wide.add_setter(&rail, "visible", Some(&true.to_value()));
    win.widget().add_breakpoint(wide);
    {
        let s = stack.clone();
        win.set_select_tab(Rc::new(move |name: &str| s.set_visible_child_name(name)));
    }
    // For checking screens on a device: CLOCKCTRL_TAB=clock, CLOCKCTRL_PAGE=you|settings|…
    if let Ok(tab) = crate::test_env("CLOCKCTRL_TAB") {
        stack.set_visible_child_name(&tab);
    }
    if let Ok(p) = crate::test_env("CLOCKCTRL_PAGE") {
        unsafe { std::env::remove_var("CLOCKCTRL_PAGE") };
        let w = win.clone();
        gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(600), move || crate::ui::you::open_named(&w, &p));
    }
    // CLOCKCTRL_TEST_SOAK=<secs> (test builds): every few seconds the next tab or screen, round and round,
    // for long runs (soak.rs). "tab:<name>" picks a tab, the rest are CLOCKCTRL_PAGE screens.
    #[cfg(feature = "testhooks")]
    {
        let steps = ["tab:alarms", "tab:clock", "tab:timer", "tab:stopwatch", "you", "settings:end", "edit:new", "sunrise", "cities"]
            .into_iter()
            .map(|t| {
                let w = win.clone();
                let f: std::rc::Rc<dyn Fn()> = std::rc::Rc::new(move || match t.strip_prefix("tab:") {
                    Some(tab) => w.select_tab(tab),
                    None => crate::ui::you::open_named(&w, t),
                });
                (t, f)
            })
            .collect();
        crate::ui::soak::start(win.widget(), "CLOCKCTRL_TEST_SOAK", "CLOCKCTRL_TEST_FONT", steps);
    }
    adw::NavigationPage::builder().title("ClockCtrl").tag("home").child(&root).build()
}

/// Scrolls the tab's main list back to its top (a tap on the tab that is already open): the first
/// scrolled list on screen under `page` that isn't at its top. Animated over a quarter of a second;
/// at once when animations are off or the way is long. At the top already: nothing happens.
fn to_top(page: &gtk::Widget) {
    let mut queue = std::collections::VecDeque::from([page.clone()]);
    while let Some(w) = queue.pop_front() {
        if !w.is_mapped() {
            continue;
        }
        if let Some(sc) = w.downcast_ref::<gtk::ScrolledWindow>() {
            let adj = sc.vadjustment();
            let from = adj.value();
            if from > adj.lower() {
                let animate = gtk::Settings::default().is_none_or(|s| s.is_gtk_enable_animations()) && from - adj.lower() < 20.0 * adj.page_size().max(1.0);
                if animate {
                    let (a2, to) = (adj.clone(), adj.lower());
                    let target = adw::CallbackAnimationTarget::new(move |v| a2.set_value(v));
                    adw::TimedAnimation::builder().widget(sc).value_from(from).value_to(to).duration(250).easing(adw::Easing::EaseOutCubic).target(&target).build().play();
                } else {
                    adj.set_value(adj.lower());
                }
                return;
            }
        }
        let mut c = w.first_child();
        while let Some(x) = c {
            c = x.next_sibling();
            queue.push_back(x);
        }
    }
}
