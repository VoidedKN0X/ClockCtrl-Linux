// SPDX-License-Identifier: GPL-3.0-only
//! The tabs on the floating glass tab bar (AppRoot.kt): Alarms, Clock, Timer and Stopwatch. The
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
    if crate::data::lock::enabled() {
        let badge = gtk::Box::builder().css_classes(["profile-badge"]).halign(gtk::Align::End).valign(gtk::Align::Start).can_target(false).build();
        o.add_overlay(&badge);
    }
    o.set_valign(gtk::Align::Center);
    o.upcast()
}

/// The top of a tab: the wordmark and the profile picture.
pub fn tab_bar(win: &Window) -> adw::HeaderBar {
    let h = adw::HeaderBar::builder().show_title(false).show_end_title_buttons(false).show_start_title_buttons(false).build();
    h.pack_start(&gtk::Label::builder().label("ClockCtrl").css_classes(["wordmark"]).build());
    h.pack_end(&profile_button(win));
    h
}

/// The big title of a tab (TabTitle): the title, an optional line under it and a button.
pub fn tab_title(title: &str, sub: Option<&gtk::Label>, trailing: Option<&gtk::Widget>) -> gtk::Box {
    let row = hbox(12);
    row.set_margin_start(16);
    row.set_margin_end(12);
    row.set_margin_top(4);
    row.set_margin_bottom(6);
    let v = vbox(2);
    v.set_hexpand(true);
    v.set_valign(gtk::Align::Center);
    v.append(&gtk::Label::builder().label(title).xalign(0.0).css_classes(["tab-title"]).wrap(true).build());
    if let Some(s) = sub {
        v.append(s);
    }
    row.append(&v);
    if let Some(tr) = trailing {
        tr.set_valign(gtk::Align::Center);
        row.append(tr);
    }
    row
}

pub fn page(win: &Window) -> adw::NavigationPage {
    let stack = adw::ViewStack::new();
    let tabs = [
        ("alarms", t("Alarms"), "alarm-symbolic"),
        ("clock", t("Clock"), "clockctrl-public-symbolic"),
        ("timer", t("Timer"), "clockctrl-timer-symbolic"),
        ("stopwatch", t("Stopwatch"), "clockctrl-timelapse-symbolic"),
    ];
    let mut headers = vec![];
    for (name, title, icon) in tabs {
        let content: gtk::Widget = match name {
            "alarms" => crate::ui::alarms::view(win),
            "clock" => crate::ui::clock::view(win),
            "timer" => crate::ui::timer::view(win),
            _ => crate::ui::stopwatch::view(win),
        };
        let header = tab_bar(win);
        let tv = adw::ToolbarView::new();
        tv.add_top_bar(&header);
        tv.set_content(Some(&content));
        stack.add_titled_with_icon(&tv, Some(name), title, icon);
        headers.push(header);
    }
    let switcher = adw::ViewSwitcher::builder().stack(&stack).policy(adw::ViewSwitcherPolicy::Narrow).build();
    let bar = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    bar.add_css_class("ctrl-tabbar");
    bar.set_halign(gtk::Align::Center);
    bar.set_valign(gtk::Align::End);
    bar.append(&switcher);
    let overlay = gtk::Overlay::new();
    overlay.set_child(Some(&stack));
    overlay.add_overlay(&bar);
    // Tablets and landscape: the tabs move to the header (Android's side rail).
    let wide = adw::Breakpoint::new(adw::BreakpointCondition::new_length(adw::BreakpointConditionLengthType::MinWidth, 700.0, adw::LengthUnit::Sp));
    wide.add_setter(&bar, "visible", Some(&false.to_value()));
    for h in &headers {
        let top = adw::ViewSwitcher::builder().stack(&stack).policy(adw::ViewSwitcherPolicy::Wide).visible(false).build();
        h.set_title_widget(Some(&top));
        h.set_show_title(true);
        wide.add_setter(&top, "visible", Some(&true.to_value()));
    }
    win.widget().add_breakpoint(wide);
    {
        let s = stack.clone();
        win.set_select_tab(Rc::new(move |name: &str| s.set_visible_child_name(name)));
    }
    // For checking screens on a device: CLOCKCTRL_TAB=clock, CLOCKCTRL_PAGE=you|settings|…
    if let Ok(tab) = std::env::var("CLOCKCTRL_TAB") {
        stack.set_visible_child_name(&tab);
    }
    if let Ok(p) = std::env::var("CLOCKCTRL_PAGE") {
        unsafe { std::env::remove_var("CLOCKCTRL_PAGE") };
        let w = win.clone();
        gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(600), move || crate::ui::you::open_named(&w, &p));
    }
    adw::NavigationPage::builder().title("ClockCtrl").tag("home").child(&overlay).build()
}
