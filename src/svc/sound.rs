// SPDX-License-Identifier: GPL-3.0-only
//! The ringing sound (RingService.kt's player): the alarm's sound file on a loop through
//! GStreamer and PipeWire (as an Alarm stream), growing louder if asked. A file that won't play
//! falls back to the default alarm sound, and that to a built-in beep, so an alarm is never
//! silent.

use std::cell::RefCell;

use gst::prelude::*;
use gtk::glib;

pub const DEFAULT_SOUND: &str = "/usr/share/sounds/freedesktop/stereo/alarm-clock-elapsed.oga";

/// How long a sound file may take to start before the beep fills in.
const WATCHDOG_MS: u64 = 2000;

struct Playing {
    serial: u64,
    pipeline: Option<gst::Element>,
    _watch: Option<gst::bus::BusWatchGuard>,
    beep: Option<gst::Element>,
    timers: Vec<glib::SourceId>,
    volume: f64,
    started: bool,
}

thread_local! {
    static NOW: RefCell<Option<Playing>> = const { RefCell::new(None) };
    static GEN: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

fn sink() -> Option<gst::Element> {
    if let Ok(s) = gst::ElementFactory::make("pulsesink").build() {
        if let Ok(props) = "props,media.role=alarm".parse::<gst::Structure>() {
            s.set_property("stream-properties", props);
        }
        return Some(s);
    }
    gst::ElementFactory::make("autoaudiosink").build().ok()
}

fn is_current(serial: u64) -> bool {
    NOW.with(|n| n.borrow().as_ref().is_some_and(|p| p.serial == serial))
}

fn with_now(serial: u64, f: impl FnOnce(&mut Playing)) {
    NOW.with(|n| {
        if let Some(p) = n.borrow_mut().as_mut().filter(|p| p.serial == serial) {
            f(p);
        }
    });
}

/// Plays [ringtone] (None: the default alarm sound, "": silent) until [stop].
pub fn play(ringtone: Option<&str>, gradual_seconds: i32) {
    stop();
    if ringtone == Some("") {
        return;
    }
    let serial = GEN.with(|g| {
        g.set(g.get() + 1);
        g.get()
    });
    NOW.with(|n| n.replace(Some(Playing { serial, pipeline: None, _watch: None, beep: None, timers: vec![], volume: 1.0, started: false })));
    let mut candidates: Vec<String> = vec![];
    if let Some(r) = ringtone.filter(|r| std::path::Path::new(r).is_file()) {
        candidates.push(r.to_string());
    }
    candidates.push(DEFAULT_SOUND.to_string());
    let w = glib::timeout_add_local_once(std::time::Duration::from_millis(WATCHDOG_MS), move || {
        let waiting = NOW.with(|n| n.borrow().as_ref().is_some_and(|p| p.serial == serial && !p.started));
        if waiting {
            start_beep(serial);
        }
    });
    with_now(serial, |p| p.timers.push(w));
    try_next(serial, candidates, 0, gradual_seconds);
}

fn try_next(serial: u64, candidates: Vec<String>, index: usize, gradual: i32) {
    if !is_current(serial) {
        return;
    }
    let Some(path) = candidates.get(index).cloned() else {
        start_beep(serial);
        return;
    };
    let Ok(pb) = gst::ElementFactory::make("playbin").build() else {
        start_beep(serial);
        return;
    };
    let uri = glib::filename_to_uri(&path, None).map(|u| u.to_string()).unwrap_or_default();
    pb.set_property("uri", &uri);
    if let Some(s) = sink() {
        pb.set_property("audio-sink", &s);
    }
    // No video, ever.
    if let Ok(fake) = gst::ElementFactory::make("fakesink").build() {
        pb.set_property("video-sink", &fake);
    }
    let start_volume = if gradual > 0 { 0.05 } else { 1.0 };
    pb.set_property("volume", start_volume);
    let Some(bus) = pb.bus() else { return };
    let pb2 = pb.clone();
    let cands = candidates.clone();
    let watch = bus.add_watch_local(move |_, msg| {
        use gst::MessageView;
        match msg.view() {
            MessageView::Eos(_) => {
                // On a loop.
                let _ = pb2.seek_simple(gst::SeekFlags::FLUSH, gst::ClockTime::ZERO);
            }
            MessageView::Error(_) => {
                let was_started = NOW.with(|n| n.borrow().as_ref().is_some_and(|p| p.serial == serial && p.started));
                let _ = pb2.set_state(gst::State::Null);
                with_now(serial, |p| {
                    p.pipeline = None;
                    p.started = false;
                });
                if was_started {
                    // The sound broke while ringing: the beep takes over.
                    start_beep(serial);
                } else {
                    let c = cands.clone();
                    glib::idle_add_local_once(move || try_next(serial, c, index + 1, gradual));
                }
                return glib::ControlFlow::Break;
            }
            MessageView::StateChanged(s) if s.src().is_some_and(|x| x == &pb2) && s.current() == gst::State::Playing => {
                let first = NOW.with(|n| n.borrow_mut().as_mut().filter(|p| p.serial == serial).map(|p| !std::mem::replace(&mut p.started, true)).unwrap_or(false));
                if first {
                    stop_beep(serial);
                    if gradual > 0 {
                        ramp(serial, gradual);
                    }
                }
            }
            _ => {}
        }
        glib::ControlFlow::Continue
    });
    with_now(serial, |p| {
        p.volume = start_volume;
        p.pipeline = Some(pb.clone());
        p._watch = watch.ok();
    });
    if pb.set_state(gst::State::Playing).is_err() {
        let _ = pb.set_state(gst::State::Null);
        with_now(serial, |p| p.pipeline = None);
        glib::idle_add_local_once(move || try_next(serial, candidates, index + 1, gradual));
    }
}

/// From quiet to full over [seconds].
fn ramp(serial: u64, seconds: i32) {
    let step = 1.0 / seconds.max(1) as f64;
    let id = glib::timeout_add_local(std::time::Duration::from_secs(1), move || {
        let mut more = false;
        with_now(serial, |p| {
            p.volume = (p.volume + step).min(1.0);
            if let Some(pb) = &p.pipeline {
                pb.set_property("volume", p.volume);
            }
            more = p.volume < 1.0;
        });
        if more { glib::ControlFlow::Continue } else { glib::ControlFlow::Break }
    });
    with_now(serial, |p| p.timers.push(id));
}

/// The built-in beep: 800 ms of tone every 1.5 s.
fn start_beep(serial: u64) {
    if !is_current(serial) || NOW.with(|n| n.borrow().as_ref().is_some_and(|p| p.beep.is_some())) {
        return;
    }
    let Ok(src) = gst::ElementFactory::make("audiotestsrc").property_from_str("wave", "sine").property("freq", 880.0f64).property("volume", 0.0f64).build() else { return };
    let Ok(conv) = gst::ElementFactory::make("audioconvert").build() else { return };
    let Some(out) = sink() else { return };
    let pipe = gst::Pipeline::new();
    if pipe.add_many([&src, &conv, &out]).is_err() || gst::Element::link_many([&src, &conv, &out]).is_err() {
        return;
    }
    let _ = pipe.set_state(gst::State::Playing);
    let mut tick = 0u32;
    let src2 = src.clone();
    let id = glib::timeout_add_local(std::time::Duration::from_millis(100), move || {
        // 8 ticks on, 7 off.
        src2.set_property("volume", if tick % 15 < 8 { 0.7f64 } else { 0.0f64 });
        tick += 1;
        glib::ControlFlow::Continue
    });
    with_now(serial, |p| {
        p.beep = Some(pipe.upcast());
        p.timers.push(id);
    });
}

fn stop_beep(serial: u64) {
    with_now(serial, |p| {
        if let Some(b) = p.beep.take() {
            let _ = b.set_state(gst::State::Null);
        }
    });
}

pub fn stop() {
    let Some(p) = NOW.with(|n| n.borrow_mut().take()) else { return };
    for t in p.timers {
        remove_source(t);
    }
    if let Some(pb) = p.pipeline {
        let _ = pb.set_state(gst::State::Null);
    }
    if let Some(b) = p.beep {
        let _ = b.set_state(gst::State::Null);
    }
}

/// The sound files offered in the sound picker: (path, name). The phone's alarm sounds first.
pub fn sounds() -> Vec<(String, String)> {
    let mut out = vec![];
    for dir in ["/usr/share/sounds/gnome/default/alarms", "/usr/share/sounds/freedesktop/stereo", "/usr/share/sounds/phosh/stereo"] {
        let Ok(rd) = std::fs::read_dir(dir) else { continue };
        let mut files: Vec<_> = rd.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "oga" || x == "ogg" || x == "wav" || x == "flac")).collect();
        files.sort();
        for p in files {
            let stem = p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
            if dir.contains("freedesktop") && !["alarm-clock-elapsed", "bell", "complete", "message", "phone-incoming-call", "window-attention"].contains(&stem.as_str()) {
                continue;
            }
            out.push((p.to_string_lossy().to_string(), pretty(&stem)));
        }
    }
    out
}

/// "glass-bell" → "Glass bell"
pub fn pretty(stem: &str) -> String {
    let s = stem.replace(['-', '_'], " ");
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

/// Removes a main-loop source that may already have ended by itself.
pub fn remove_source(id: glib::SourceId) {
    if let Some(s) = glib::MainContext::default().find_source_by_id(&id) {
        s.destroy();
    }
}
