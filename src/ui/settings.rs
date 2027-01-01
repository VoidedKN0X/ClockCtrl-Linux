// SPDX-License-Identifier: GPL-3.0-only
//! Settings (SettingsScreen.kt, BackupSection.kt): alarms, timers, the clock, export and import,
//! appearance, and privacy and security with the app lock.

use adw::prelude::*;
use gtk::{gio, glib};

use crate::data::backup::{self, BackupError, SettingsBackup};
use crate::data::settings::{self, WeekStart, LOCK_TIMEOUTS};
use crate::data::{fprint, lock, store, tz};
use crate::events::{self, Event};
use crate::i18n::{f, plural, t};
use crate::rt;
use crate::svc::ops;
use crate::ui::widgets::*;
use crate::ui::window::Window;

const BEFORE_UNLOCK: &str = "After the phone restarts, alarms and timers also ring at the login screen, with the usual alarm sound instead of one you chose. An alarm with a sum can only be snoozed there.";

pub fn page(win: &Window) -> adw::NavigationPage {
    let col = column();
    build(win, &col);
    let page = sub_page(t("Settings"), "settings", &scrolled(&col));
    let (w, c) = (win.clone(), col.clone());
    page.connect_showing(move |_| {
        clear(&c);
        build(&w, &c);
    });
    for e in [Event::Settings, Event::Clock] {
        let (w, c) = (win.clone(), col.clone());
        events::on(e, &col, move || {
            let sc = c.ancestor(gtk::ScrolledWindow::static_type()).and_downcast::<gtk::ScrolledWindow>();
            let v = sc.as_ref().map(|s| s.vadjustment().value());
            clear(&c);
            build(&w, &c);
            if let (Some(s), Some(v)) = (sc, v) {
                glib::idle_add_local_once(move || s.vadjustment().set_value(v));
            }
        });
    }
    page
}

fn set(f: impl FnOnce(&mut settings::Settings)) {
    settings::update(f);
    events::emit(Event::Settings);
}

fn minutes(n: i32) -> String {
    plural(n as i64, "{n} minute", "{n} minutes", &[])
}

pub fn theme_name(k: &str) -> &'static str {
    match k {
        "light" => t("Light"),
        "dark" => t("Dark"),
        "black" => t("Pure black"),
        _ => t("Follow system"),
    }
}

pub fn lock_timeout_label(s: i64) -> &'static str {
    match s {
        0 => t("As soon as you leave the app"),
        60 => t("After 1 minute away"),
        300 => t("After 5 minutes away"),
        900 => t("After 15 minutes away"),
        3600 => t("After 1 hour away"),
        _ => t("Only when the app restarts"),
    }
}

fn week_label(w: WeekStart) -> &'static str {
    match w {
        WeekStart::Phone => t("Phone's setting"),
        WeekStart::Monday => t("Monday"),
        WeekStart::Saturday => t("Saturday"),
        WeekStart::Sunday => t("Sunday"),
    }
}

/// Opens a page of the phone's Settings app; a toast when there's none.
fn open_settings(win: &Window, panel: &str) {
    lock::expect_return();
    if std::process::Command::new("gnome-control-center").arg(panel).spawn().is_err() {
        win.toast(t("No app on this phone can open that"));
    }
}

fn build(win: &Window, col: &gtk::Box) {
    let s = settings::load();
    let d = store::get();
    let parent = win.widget();

    let g = group(Some(t("Alarms")), Some(t("Alarms ring at alarm volume, even in Do Not Disturb, over the lock screen and right after the phone wakes from sleep.")));
    g.add(&choice_row(parent, t("Snooze length"), "clockctrl-snooze-symbolic", [1, 3, 5, 10, 15, 20, 30].iter().map(|m| (*m, minutes(*m))).collect(), d.snooze_minutes, Some(minutes(d.snooze_minutes)), |m| {
        store::update(|d| d.snooze_minutes = m);
    }));
    g.add(&choice_row(parent, t("Silence after"), "clockctrl-timer-off-symbolic", [1, 5, 10, 15, 20, 30].iter().map(|m| (*m, minutes(*m))).collect(), d.ring_minutes, Some(minutes(d.ring_minutes)), |m| {
        store::update(|d| d.ring_minutes = m);
    }));
    let grad = vec![(0, t("Off").to_string()), (15, f("{n} seconds", &[("n", &15)])), (30, f("{n} seconds", &[("n", &30)])), (60, t("1 minute").to_string()), (120, minutes(2))];
    g.add(&choice_row(parent, t("Gradually louder"), "clockctrl-trending-up-symbolic", grad, d.gradual_seconds, None, |s| {
        store::update(|d| d.gradual_seconds = s);
    }));
    let before = |m: i32| match m {
        0 => t("Off").to_string(),
        60 => f("{time} before", &[("time", &t("1 hour"))]),
        m if m % 60 == 0 => f("{time} before", &[("time", &f("{n} hours", &[("n", &(m / 60))]))]),
        m => f("{time} before", &[("time", &minutes(m))]),
    };
    g.add(&choice_row(parent, t("Notice before an alarm"), "clockctrl-snooze-symbolic", crate::svc::upcoming::CHOICES.iter().map(|m| (*m, before(*m))).collect(), d.upcoming_minutes, Some(before(d.upcoming_minutes)), |m| {
        store::update(|d| d.upcoming_minutes = m);
    }));
    g.add(&choice_row(parent, t("Week starts on"), "clockctrl-week-symbolic", WeekStart::ALL.iter().map(|w| (*w, week_label(*w).to_string())).collect(), s.week_start, None, |w| set(|s| s.week_start = w)));
    let vol_name = |v: i32| if v <= 0 { t("Phone's volume").to_string() } else { format!("{v} %") };
    g.add(&choice_row(parent, t("Alarm volume"), "audio-volume-high-symbolic", [0, 50, 60, 70, 80, 90, 100].iter().map(|v| (*v, vol_name(*v))).collect(), d.alarm_volume, Some(vol_name(d.alarm_volume)), |v| {
        store::update(|d| d.alarm_volume = v);
    }));
    col.append(&g);

    let g = group(Some(t("Timers")), None);
    {
        let w = win.clone();
        g.add(&nav_row(t("Timer sound"), Some(&crate::ui::alarms::ringtone_name(d.timer_ringtone.as_deref())), Some("folder-music-symbolic"), move || {
            crate::ui::alarms::sound_sheet(w.widget(), store::get().timer_ringtone, |v| {
                store::update(|d| d.timer_ringtone = v);
            });
        }));
    }
    g.add(&switch_row(t("Vibrate"), None, Some("clockctrl-vibration-symbolic"), d.timer_vibrate, |on| {
        store::update(|d| d.timer_vibrate = on);
    }));
    col.append(&g);

    let g = group(Some(t("Clock")), None);
    g.add(&switch_row(t("Show seconds"), None, Some("clockctrl-timer-symbolic"), s.show_seconds, |on| set(|s| s.show_seconds = on)));
    let unlock = crate::svc::login::installed().then(|| {
        switch_row(t("Ring before the first unlock"), Some(t(BEFORE_UNLOCK)), Some("alarm-symbolic"), s.ring_before_unlock, |on| {
            set(|s| s.ring_before_unlock = on);
            crate::svc::sched::reschedule();
        })
    });
    // Without ClockCtrl in the background nobody goes on with the alarm after the login.
    let before = {
        let r = unlock.clone();
        move |background: bool| {
            if let Some(r) = &r {
                r.set_sensitive(background);
                r.set_subtitle(&glib::markup_escape_text(if background { t(BEFORE_UNLOCK) } else { t("Needs \"Run in the background\", so that ClockCtrl can go on with the alarm after you log in.") }));
            }
        }
    };
    before(s.run_in_background);
    g.add(&switch_row(
        t("Run in the background"),
        Some(t("Alarms and timers ring with ClockCtrl closed, and it starts when you log in. Off: they only ring while ClockCtrl is open.")),
        Some("alarm-symbolic"),
        s.run_in_background,
        move |on| {
            set(|s| s.run_in_background = on);
            crate::set_background(on);
            before(on);
            crate::svc::sched::reschedule();
        },
    ));
    if let Some(r) = &unlock {
        g.add(r);
    }
    let w = win.clone();
    g.add(&nav_row(t("Date and time"), Some(t("Time zone and automatic time, in the phone's settings")), Some("preferences-system-time-symbolic"), move || open_settings(&w, "datetime")));
    col.append(&g);

    backup_group(win, col);

    let g = group(Some(t("Appearance")), None);
    g.add(&choice_row(parent, t("Theme"), "weather-clear-night-symbolic", crate::theme::CHOICES.iter().map(|(k, _)| (k.to_string(), theme_name(k).to_string())).collect(), s.theme.clone(), None, |c| {
        set(|s| s.theme = c.clone());
        crate::theme::apply(&c);
    }));
    g.add(&switch_row(t("Colour from wallpaper"), Some(t("Use your wallpaper's colour as the accent instead of this app's own")), Some("preferences-color-symbolic"), s.wallpaper_colour, |on| {
        let s = settings::update(|s| s.wallpaper_colour = on);
        crate::theme::set_options(s.wallpaper_colour, s.reduce_transparency);
        events::emit(Event::Settings);
    }));
    g.add(&switch_row(t("Reduce transparency"), Some(t("Solid panels instead of glass, nothing blurred")), Some("view-restore-symbolic"), s.reduce_transparency, |on| {
        let s = settings::update(|s| s.reduce_transparency = on);
        crate::theme::set_options(s.wallpaper_colour, s.reduce_transparency);
    }));
    col.append(&g);

    privacy_group(win, col, &s);
}

fn read_small(p: &std::path::Path) -> Option<String> {
    match std::fs::metadata(p) {
        Ok(m) if m.len() as usize > backup::MAX_BYTES => None,
        Ok(_) => std::fs::read(p).ok().map(|b| String::from_utf8_lossy(&b).to_string()),
        Err(_) => None,
    }
}

fn save_to(win: &Window, name: String, text: impl Fn() -> String + 'static) {
    lock::expect_return();
    let d = gtk::FileDialog::builder().initial_name(name).modal(true).build();
    let w = win.clone();
    d.save(Some(win.widget()), gio::Cancellable::NONE, move |res| {
        let Ok(file) = res else { return };
        let ok = file.path().is_some_and(|p| crate::data::save_as::write(&p, text().as_bytes()).is_ok());
        w.toast(if ok { t("File saved") } else { t("Couldn't save the file") });
    });
}

fn open_file(win: &Window, then: impl Fn(&Window, String) + 'static) {
    lock::expect_return();
    let d = gtk::FileDialog::builder().modal(true).build();
    let w = win.clone();
    d.open(Some(win.widget()), gio::Cancellable::NONE, move |res| {
        let Ok(file) = res else { return };
        match file.path().and_then(|p| read_small(&p)) {
            Some(text) => then(&w, text),
            None => w.toast(t("This isn't a ClockCtrl file of that kind, or it's damaged.")),
        }
    });
}

fn failed(win: &Window, e: BackupError) {
    win.toast(if e == BackupError::TooNew { t("This file is from a newer ClockCtrl. Update ClockCtrl first.") } else { t("This isn't a ClockCtrl file of that kind, or it's damaged.") });
}

fn backup_group(win: &Window, col: &gtk::Box) {
    let d = store::get();
    let g = group(Some(t("Export and import")), Some(t("Alarms and settings are saved as JSON files in a place you pick, to move them to another phone or keep a copy. A settings file never holds the app lock or its PIN, and importing one can't turn the app lock off. Timer sounds aren't included; an alarm sound that doesn't exist on this phone becomes the default alarm sound.")));
    let n = d.alarms.len() as i64;
    let exp = row(t("Export alarms"), Some(&plural(n, "{n} alarm to a file", "{n} alarms to a file", &[])), Some("clockctrl-download-symbolic"));
    if n > 0 {
        exp.set_activatable(true);
        let w = win.clone();
        exp.connect_activated(move |_| {
            save_to(&w, format!("clockctrl-alarms-{}.json", crate::ui::util::today_iso()), || backup::export_alarms(&store::get().alarms, env!("CARGO_PKG_VERSION"), &crate::ui::util::now_iso()));
        });
    }
    g.add(&exp);
    let w = win.clone();
    g.add(&action_row(t("Import alarms"), Some(t("Add the alarms from a ClockCtrl alarms file, or replace yours with them")), Some("clockctrl-alarm-add-symbolic"), move || {
        open_file(&w, |w, text| match backup::parse_alarms(&text) {
            Ok(b) => import_alarms_question(w, b),
            Err(e) => failed(w, e),
        });
    }));
    let w = win.clone();
    g.add(&action_row(t("Export settings"), Some(t("Alarm and timer settings, the clock and your world clock cities")), Some("clockctrl-upload-symbolic"), move || {
        save_to(&w, format!("clockctrl-settings-{}.json", crate::ui::util::today_iso()), || {
            let s = settings::load();
            let d = store::get();
            backup::export_settings(&SettingsBackup {
                app_version: Some(env!("CARGO_PKG_VERSION").into()),
                created_at: Some(crate::ui::util::now_iso()),
                week_start: Some(s.week_start.name().into()),
                show_seconds: Some(s.show_seconds),
                hide_screenshots: Some(false),
                hide_recents: Some(false),
                snooze_minutes: Some(d.snooze_minutes),
                ring_minutes: Some(d.ring_minutes),
                gradual_seconds: Some(d.gradual_seconds),
                upcoming_minutes: Some(d.upcoming_minutes),
                timer_vibrate: Some(d.timer_vibrate),
                cities: Some(d.cities.clone()),
                ..Default::default()
            })
        });
    }));
    let w = win.clone();
    g.add(&action_row(t("Import settings"), Some(t("From a ClockCtrl settings file")), Some("document-revert-symbolic"), move || {
        open_file(&w, |w, text| match backup::parse_settings(&text) {
            Ok(b) => import_settings_question(w, b),
            Err(e) => failed(w, e),
        });
    }));
    col.append(&g);
}

fn import_alarms_question(win: &Window, b: backup::AlarmsBackup) {
    let here = store::get().alarms.len() as i64;
    let n = b.alarms.len() as i64;
    let when: String = b.created_at.clone().unwrap_or_else(|| "?".into()).chars().take(10).collect();
    let mut body = plural(n, "The file from {date} has {n} alarm. It is set up as a new alarm, switched on or off as in the file.", "The file from {date} has {n} alarms. They are set up as new alarms, each switched on or off as in the file.", &[("date", &when)]);
    if here > 0 {
        body += "\n\n";
        body += &plural(here, "You have {n} alarm now. Add keeps it; Replace deletes it first.", "You have {n} alarms now. Add keeps them; Replace deletes them first.", &[]);
    }
    let d = adw::AlertDialog::new(Some(t("Import alarms?")), Some(&body));
    d.add_responses(&[("cancel", t("Cancel")), ("add", t("Add"))]);
    if here > 0 {
        d.add_response("replace", t("Replace"));
        d.set_response_appearance("replace", adw::ResponseAppearance::Destructive);
    }
    d.set_response_appearance("add", adw::ResponseAppearance::Suggested);
    d.connect_map(|d| crate::ui::widgets::whole_buttons(d.upcast_ref()));
    d.set_default_response(Some("cancel"));
    let w = win.clone();
    d.connect_response(None, move |_, r| {
        if r != "add" && r != "replace" {
            return;
        }
        let replace = r == "replace";
        if replace {
            for a in store::get().alarms {
                ops::delete_alarm(a.id);
            }
        }
        // Reserve the ids in one step.
        let mut first = 0;
        store::update(|d| {
            first = d.next_id;
            d.next_id += b.alarms.len() as i32;
        });
        for a in backup::to_alarms(&b, first, &crate::ui::util::today_iso(), |p| std::path::Path::new(p).is_file()) {
            ops::save_alarm(a);
        }
        // (Not saved: that is said instead.)
        if !store::unsaved() {
            w.toast(if replace { t("Your alarms were replaced") } else { t("Alarms added") });
        }
    });
    d.present(Some(win.widget()));
    auto_respond(&d);
}

fn import_settings_question(win: &Window, b: SettingsBackup) {
    let when: String = b.created_at.clone().unwrap_or_else(|| "?".into()).chars().take(10).collect();
    let cities = b.cities.as_ref().map(|c| c.len()).unwrap_or(0);
    let w = win.clone();
    confirm(win.widget(), t("Import settings?"), &f("The settings from the file of {date} replace these settings here: snooze length, silence after, gradual volume, vibration for timers, first day of the week, seconds on the clock and your world clock cities ({n} in the file). Your alarms, timers, timer sound and app lock stay as they are.", &[("date", &when), ("n", &cities)]), t("Import"), false, move || {
        let zones = tz::all_zones();
        store::update(|d| backup::apply_clock_settings(&b, d, |z| zones.iter().any(|x| x == z)));
        let ok = settings::change(|s| {
            if let Some(ws) = b.week_start.as_deref().and_then(WeekStart::of) {
                s.week_start = ws;
            }
            if let Some(v) = b.show_seconds {
                s.show_seconds = v;
            }
        }).1;
        events::emit(Event::Settings);
        if ok && !store::unsaved() {
            w.toast(t("Settings imported"));
        }
    });
}

fn privacy_group(win: &Window, col: &gtk::Box, s: &settings::Settings) {
    let g = group(Some(t("Privacy and security")), Some(t("ClockCtrl works fully offline: it has no internet permission, analytics or tracking. Your alarms, timers and cities stay on this phone.")));
    let w = win.clone();
    let sw = switch_row(t("App lock"), Some(t("Ask for an app PIN (and optionally your fingerprint) when opening ClockCtrl. Ringing alarms and timers can always be stopped.")), Some("system-lock-screen-symbolic"), lock::enabled(), move |on| {
        if on == lock::enabled() {
            return;
        }
        if on {
            crate::ui::lock::enable(&w);
        } else {
            crate::ui::lock::disable(&w);
        }
    });
    // Back on Settings without finishing the PIN page: the switch shows the real state.
    sw.connect_map(|r| r.set_active(lock::enabled()));
    g.add(&sw);
    if lock::enabled() {
        let w = win.clone();
        g.add(&nav_row(t("Change app PIN"), Some(&f("At least {n} digits, separate from your phone's PIN", &[("n", &lock::PIN_MIN)])), Some("dialog-password-symbolic"), move || crate::ui::lock::change(&w)));
        let fp_on = lock::fingerprint_enabled();
        let fp = switch_row(t("Unlock with fingerprint"), Some(t("Your fingerprint, checked by the phone itself. The PIN is still needed after a restart and every 72 hours.")), Some("auth-fingerprint-symbolic"), fp_on, {
            let w = win.clone();
            move |on| {
                if on == lock::fingerprint_enabled() {
                    return;
                }
                if !on {
                    rt::spawn_local(async { rt::run(lock::disable_fingerprint()).await });
                    return;
                }
                let w2 = w.clone();
                crate::ui::lock::before_fingerprint(&w, std::rc::Rc::new(move |at| {
                    if lock::locks() != at {
                        return;
                    }
                    // Confirm your fingerprint once before it can unlock.
                    let w = w2.clone();
                    w.toast(t("Touch the fingerprint sensor"));
                    rt::spawn_local(async move {
                        let front = w.widget().clone();
                        let stays = crate::ui::lock::page_stays(&w);
                        let matched = fprint::ask(None, || lock::locks() == at && front.is_active() && stays()).await == fprint::Answer::Match;
                        let fingers = if matched { fprint::fingers().await } else { None };
                        let ok = lock::locks() == at && rt::run(lock::enable_fingerprint(fingers)).await;
                        if lock::locks() != at {
                            return;
                        }
                        if !ok {
                            w.toast(t("Couldn't set up fingerprint unlock"));
                        }
                        events::emit(Event::Settings);
                    });
                }));
            }
        });
        // Left without the PIN: the switch shows the real state again.
        fp.connect_map(|r| r.set_active(lock::fingerprint_enabled()));
        if !fp_on {
            let fp2 = fp.clone();
            fp.set_sensitive(false);
            rt::spawn_local(async move {
                let have = fprint::available().await;
                fp2.set_sensitive(have);
                if !have {
                    fp2.set_subtitle(t("Set up a fingerprint on this phone first"));
                }
            });
        }
        g.add(&fp);
        g.add(&choice_row(win.widget(), t("Lock again"), "alarm-symbolic", LOCK_TIMEOUTS.iter().map(|s| (*s, lock_timeout_label(*s).to_string())).collect(), s.lock_timeout, None, |v| set(|s| s.lock_timeout = v)));
    }
    col.append(&g);
}
