// SPDX-License-Identifier: GPL-3.0-only
//! ClockCtrl for Linux phones: alarms, world clock, timers and a stopwatch, on GTK4/libadwaita.
//! It never goes online.
//!
//! One process does everything: it starts at login (--background, no window), keeps running
//! when the window closes, sets the wake-ups and rings alarms and timers. Opening ClockCtrl
//! again shows the window of that same process.

mod app;
mod data;
mod events;
mod haptic;
mod i18n;
mod intact;
mod rt;
mod saved;
mod svc;
mod theme;
mod ui;

use adw::prelude::*;
use gtk::{gio, glib};

pub const APP_ID: &str = "com.vknxworks.ClockCtrl";

const HELP: &str = "Usage: clockctrl [OPTION]

  --background             start without a window (at login): alarms and timers ring
  --alarms | --clock | --timer | --stopwatch
                           open that tab
  --new-alarm              open the alarm editor for a new alarm
  --set-alarm HH:MM        set an alarm (like Android's \"Set alarm\"), with
      [--label TEXT] [--days 1,2,3,4,5] [--skip-ui]
                           days are 1 = Monday … 7 = Sunday; without them it rings once
  --set-timer SECONDS      start a timer (like \"Set timer\"), with [--label TEXT] [--skip-ui]
  --snooze-alarm           snooze the ringing alarm
  --dismiss-alarm          dismiss the ringing alarm (shows the sum if it has one)
  --quit                   stop ClockCtrl (alarms won't ring until it runs again)

Other apps can do the same over D-Bus: the actions app.set-alarm (iis: hour, minute,
label) and app.set-timer (is: seconds, label) on com.vknxworks.ClockCtrl.
";


/// Test runs only (the `testhooks` feature, and unit tests): an environment hook. Release builds
/// never read these (and don't contain their names).
#[allow(dead_code)]
pub fn test_env(name: &str) -> Result<String, std::env::VarError> {
    if cfg!(any(test, feature = "testhooks")) { std::env::var(name) } else { Err(std::env::VarError::NotPresent) }
}

/// [test_env] for `var_os`.
#[allow(dead_code)]
pub fn test_env_os(name: &str) -> Option<std::ffi::OsString> {
    if cfg!(any(test, feature = "testhooks")) { std::env::var_os(name) } else { None }
}

/// SIGTERM (logout, `kill`) quits like Quit, so shutdown runs (notifications withdrawn, files
/// closed). The handler only writes to a pipe; a thread waiting on it asks the main loop to quit,
/// so nothing polls.
fn quit_on_term() {
    use std::sync::atomic::{AtomicI32, Ordering};
    static FD: AtomicI32 = AtomicI32::new(-1);
    extern "C" fn on_term(_: libc::c_int) {
        let fd = FD.load(Ordering::Relaxed);
        if fd >= 0 {
            // write() is async-signal-safe.
            unsafe { libc::write(fd, b"q".as_ptr().cast(), 1) };
        }
    }
    let mut p = [0; 2];
    if unsafe { libc::pipe2(p.as_mut_ptr(), libc::O_CLOEXEC) } != 0 {
        return;
    }
    FD.store(p[1], Ordering::Relaxed);
    unsafe { libc::signal(libc::SIGTERM, on_term as *const () as libc::sighandler_t) };
    let rd = p[0];
    let _ = std::thread::Builder::new().name("term".into()).spawn(move || {
        let mut b = [0u8; 1];
        loop {
            let n = unsafe { libc::read(rd, b.as_mut_ptr().cast(), 1) };
            if n == 1 {
                break;
            }
            if n < 0 && std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted {
                continue;
            }
            return;
        }
        glib::MainContext::default().invoke(|| {
            if let Some(a) = crate::app::get() {
                a.quit();
            }
        });
    });
}

fn main() -> glib::ExitCode {
    // The main thread owns the main context from here on: a thread that is ready before run() starts would take it otherwise, and the app wouldn't open.
    let context = gtk::glib::MainContext::default();
    let _main = context.acquire();
    data::guard::harden_process();
    let _ = rt::rt();
    // How the lock's file is, before anything is written.
    data::lock::init();
    // The app lock's state in the keyring and in the app's files are brought in line, off the start
    // path (it asks the keyring). A lock that was taken off by deleting a file comes back on.
    std::thread::spawn(|| {
        let turned_on = data::lock::reconcile();
        gtk::glib::MainContext::default().invoke(move || ui::lock::settled(turned_on));
    });
    let _ = gst::init();
    gio::resources_register_include!("clockctrl.gresource").expect("bundled resources");
    // A test run with its own data is a separate app, so it never talks to the real ClockCtrl.
    let id = if data::paths::test_dir().is_some() { format!("{APP_ID}.Test") } else { APP_ID.to_string() };
    let app = adw::Application::builder().application_id(id).flags(gio::ApplicationFlags::HANDLES_COMMAND_LINE).build();
    app.connect_startup(|app| {
        // The phone locks its screen or goes to sleep: ClockCtrl locks with it.
        data::guard::on_screen_lock(|| {
            if data::lock::enabled() {
                match ui::window::Window::current() {
                    Some(w) => w.show_lock(),
                    None => data::lock::lock(),
                }
            }
        });
        app::set(app);
        #[cfg(feature = "testhooks")]
        ui::soak::font("CLOCKCTRL_TEST_FONT");
        events::init();
        if let Some(display) = gtk::gdk::Display::default() {
            gtk::IconTheme::for_display(&display).add_resource_path("/com/vknxworks/ClockCtrl/icons");
        }
        let s = data::settings::load();
        theme::init("/com/vknxworks/ClockCtrl", &s.theme, s.wallpaper_colour, s.reduce_transparency);
        install_actions(app);
        // A clock app keeps running: alarms must ring with the window closed ("Run in the
        // background", on by default).
        set_background(s.run_in_background);
        if data::paths::test_dir().is_none() {
            svc::motor::rest();
        }
        svc::sched::init();
        if let Ok(secs) = crate::test_env("CLOCKCTRL_QUIT_AFTER").map(|s| s.parse::<u32>().unwrap_or(30)) {
            let a = app.clone();
            glib::timeout_add_seconds_local_once(secs, move || a.quit());
        }
    });
    app.connect_shutdown(|_| {
        svc::notify::withdraw_all();
        // (Closed while it rings: the motor gets its usual strength back.)
        svc::system::stop_vibration();
        svc::system::restore_volume_now();
    });
    app.connect_command_line(command_line);
    let args: Vec<String> = std::env::args().collect();
    quit_on_term();
    app.run_with_args(&args)
}

fn command_line(app: &adw::Application, cl: &gio::ApplicationCommandLine) -> glib::ExitCode {
    let args: Vec<String> = cl.arguments().iter().skip(1).map(|a| a.to_string_lossy().to_string()).collect();
    let value = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned();
    let has = |name: &str| args.iter().any(|a| a == name);
    let skip_ui = has("--skip-ui");
    let label = value("--label").unwrap_or_default();
    if has("--help") || has("-h") {
        cl.print_literal(HELP);
        return glib::ExitCode::SUCCESS;
    }
    if has("--quit") {
        app.quit();
        return glib::ExitCode::SUCCESS;
    }
    if has("--background") {
        return glib::ExitCode::SUCCESS;
    }
    if has("--snooze-alarm") {
        if svc::ring::current().is_some_and(|r| !r.is_timer) {
            svc::ring::snooze();
        }
        return glib::ExitCode::SUCCESS;
    }
    if has("--dismiss-alarm") {
        dismiss_from_outside();
        return glib::ExitCode::SUCCESS;
    }
    let mut pending = vec![];
    if let Some(v) = value("--set-alarm") {
        let days: Vec<i32> = value("--days").map(|d| d.split(',').filter_map(|x| x.trim().parse().ok()).filter(|x| (1..=7).contains(x)).collect()).unwrap_or_default();
        let Some((h, m)) = parse_time(&v) else {
            cl.printerr_literal("clockctrl: --set-alarm needs a time like 07:30\n");
            return glib::ExitCode::FAILURE;
        };
        let msg = set_alarm(h, m, &label, days);
        cl.print_literal(&format!("{msg}\n"));
        if skip_ui {
            return glib::ExitCode::SUCCESS;
        }
        pending.push(ui::window::Pending::Tab("alarms"));
        pending.push(ui::window::Pending::Toast(msg));
    } else if let Some(v) = value("--set-timer") {
        match v.parse::<i64>() {
            Ok(secs) if (1..=86_400).contains(&secs) => {
                svc::ops::add_timer(secs * 1000, &label, true);
                cl.print_literal(&format!("{}\n", i18n::t("Timer started")));
                if skip_ui {
                    return glib::ExitCode::SUCCESS;
                }
                pending.push(ui::window::Pending::Toast(i18n::t("Timer started").into()));
            }
            _ => {}
        }
        pending.push(ui::window::Pending::Tab("timer"));
    }
    for (flag, tab) in [("--alarms", "alarms"), ("--clock", "clock"), ("--timer", "timer"), ("--stopwatch", "stopwatch")] {
        if has(flag) {
            pending.push(ui::window::Pending::Tab(tab));
        }
    }
    if has("--new-alarm") {
        pending.push(ui::window::Pending::NewAlarm);
    }
    activate(app, pending);
    glib::ExitCode::SUCCESS
}

/// "7:30", "07:30" or "7".
fn parse_time(s: &str) -> Option<(i32, i32)> {
    let mut it = s.trim().split([':', '.', 'h']);
    let h: i32 = it.next()?.trim().parse().ok()?;
    let m: i32 = it.next().filter(|x| !x.is_empty()).map(|x| x.trim().parse().ok()).unwrap_or(Some(0))?;
    ((0..=23).contains(&h) && (0..=59).contains(&m)).then_some((h, m))
}

/// "Set alarm" from another app: the same alarm already there is switched on instead of copied.
fn set_alarm(hour: i32, minute: i32, label: &str, days: Vec<i32>) -> String {
    let label: String = label.chars().take(60).collect();
    let d = data::store::get();
    let existing = d.alarms.iter().find(|a| a.hour == hour && a.minute == minute && a.same_days(&days) && a.label == label).cloned();
    let alarm = match existing {
        Some(a) => data::model::Alarm { enabled: true, skip_until: 0, ..a },
        None => data::model::Alarm { id: data::store::new_id(), hour, minute, days, label, ..Default::default() },
    };
    svc::ops::save_alarm(alarm);
    i18n::f("Alarm set for {time}", &[("time", &data::tz::clock_text(hour, minute))])
}

/// An alarm with a dismiss sum is only dismissed by solving it: the ringing window shows.
fn dismiss_from_outside() {
    if let Some(r) = svc::ring::current().filter(|r| !r.is_timer) {
        if r.challenge > 0 {
            ui::ringing::present();
        } else {
            svc::ring::dismiss();
        }
    }
}

fn activate(app: &adw::Application, pending: Vec<ui::window::Pending>) {
    let w = match ui::window::Window::current() {
        Some(w) => w,
        None => {
            let w = ui::window::Window::new(app);
            w.start();
            w
        }
    };
    w.present();
    for p in pending {
        w.open(p);
    }
}

thread_local! {
    static HOLD: std::cell::RefCell<Option<gio::ApplicationHoldGuard>> = const { std::cell::RefCell::new(None) };
}

/// "Run in the background": on, ClockCtrl starts at login and keeps running with its window
/// closed, so alarms and timers ring; off, no autostart entry and it quits when the window closes.
pub fn set_background(on: bool) {
    let Some(app) = app::get() else { return };
    // Take the old guard out first: dropping it may quit the app (no borrow held then).
    let old = HOLD.with(|h| h.borrow_mut().take());
    if on {
        HOLD.with(|h| h.replace(Some(old.unwrap_or_else(|| app.hold()))));
    } else {
        drop(old);
    }
    if data::paths::test_dir().is_none() || data::paths::test_autostart() {
        if on { ensure_autostart() } else { remove_autostart() }
    }
}

fn autostart_path() -> std::path::PathBuf {
    glib::user_config_dir().join("autostart").join(format!("{APP_ID}.Background.desktop"))
}

/// The installed binary: ~/.local/bin/clockctrl when it's there (install.sh), else where this one
/// runs, without the " (deleted)" Linux adds while it's being replaced.
fn stable_exe() -> Option<String> {
    let installed = glib::home_dir().join(".local/bin/clockctrl");
    if installed.exists() {
        return Some(installed.to_string_lossy().into_owned());
    }
    let exe = std::env::current_exe().ok()?.to_string_lossy().into_owned();
    Some(exe.strip_suffix(" (deleted)").unwrap_or(&exe).to_string())
}

/// Started at login, so alarms ring after a restart (Android's BOOT_COMPLETED). Written again
/// whenever it differs (a moved binary, an entry from a reinstall that says "(deleted)").
fn ensure_autostart() {
    let Some(exe) = stable_exe() else { return };
    let path = autostart_path();
    let text = format!(
        "[Desktop Entry]\nType=Application\nName=ClockCtrl\nComment=Rings your alarms and timers\nExec={exe} --background\nIcon={APP_ID}\nTerminal=false\nNoDisplay=true\nX-GNOME-Autostart-enabled=true\n"
    );
    if std::fs::read_to_string(&path).ok().as_deref() != Some(text.as_str()) {
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(&path, text);
    }
}

fn remove_autostart() {
    let _ = std::fs::remove_file(autostart_path());
}

fn install_actions(app: &adw::Application) {
    let add = |name: &str, ty: Option<&glib::VariantTy>, f: Box<dyn Fn(Option<&glib::Variant>)>| {
        let a = gio::SimpleAction::new(name, ty);
        a.connect_activate(move |_, p| f(p));
        app.add_action(&a);
    };
    let i32_of = |p: Option<&glib::Variant>| p.and_then(|v| v.get::<i32>());
    let a2 = app.clone();
    add("show-tab", Some(glib::VariantTy::STRING), Box::new(move |p| {
        let tab = match p.and_then(|v| v.get::<String>()).as_deref() {
            Some("clock") => "clock",
            Some("timer") => "timer",
            Some("stopwatch") => "stopwatch",
            _ => "alarms",
        };
        activate(&a2, vec![ui::window::Pending::Tab(tab)]);
    }));
    add("show-ringing", None, Box::new(|_| {
        if svc::ring::current().is_some() {
            ui::ringing::present();
        }
    }));
    add("show-sunrise", Some(glib::VariantTy::INT32), Box::new(move |p| {
        if let Some(id) = i32_of(p) {
            ui::sunrise::show(id);
        }
    }));
    add("snooze", None, Box::new(|_| svc::ring::snooze()));
    add("dismiss", None, Box::new(|_| dismiss_from_outside()));
    add("timer-stop", Some(glib::VariantTy::INT32), Box::new(move |p| svc::ring::stop_timer(i32_of(p))));
    for (name, f) in [("timer-add-minute", svc::ops::add_minute as fn(i32)), ("timer-pause", svc::ops::pause_timer), ("timer-resume", svc::ops::resume_timer), ("timer-reset", svc::ops::reset_timer), ("cancel-snooze", svc::ops::cancel_snooze)] {
        add(name, Some(glib::VariantTy::INT32), Box::new(move |p| {
            if let Some(id) = i32_of(p) {
                f(id);
            }
        }));
    }
    // Which alarm, and the ring its notification was shown for.
    add("alarm-skip", Some(glib::VariantTy::new("(ix)").expect("type")), Box::new(|p| {
        if let Some((id, ring_at)) = p.and_then(|v| v.get::<(i32, i64)>()) {
            svc::ops::skip_ring(id, ring_at);
        }
    }));
    add("watch-pause", None, Box::new(|_| svc::ops::watch_pause(false)));
    add("watch-resume", None, Box::new(|_| svc::ops::watch_start(false)));
    add("watch-lap", None, Box::new(|_| svc::ops::watch_lap(false)));
    add("watch-reset", None, Box::new(|_| svc::ops::watch_reset(false)));
    // For other apps, over D-Bus.
    add("set-alarm", Some(glib::VariantTy::new("(iis)").expect("type")), Box::new(|p| {
        if let Some((h, m, label)) = p.and_then(|v| v.get::<(i32, i32, String)>()) {
            if (0..=23).contains(&h) && (0..=59).contains(&m) {
                set_alarm(h, m, &label, vec![]);
            }
        }
    }));
    add("set-timer", Some(glib::VariantTy::new("(is)").expect("type")), Box::new(|p| {
        if let Some((secs, label)) = p.and_then(|v| v.get::<(i32, String)>()) {
            if (1..=86_400).contains(&secs) {
                svc::ops::add_timer(secs as i64 * 1000, &label, true);
            }
        }
    }));
    let a3 = app.clone();
    add("quit", None, Box::new(move |_| a3.quit()));
    app.set_accels_for_action("app.quit", &["<Ctrl>q"]);
}
