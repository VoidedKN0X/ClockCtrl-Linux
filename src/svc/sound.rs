// SPDX-License-Identifier: GPL-3.0-only
//! The ringing sound (RingService.kt's player): the alarm's sound file on a loop through
//! GStreamer and PipeWire (as an Alarm stream), growing louder if asked. A file that won't play
//! falls back to the default alarm sound, and that to a built-in beep. While the sound service is away
//! it is tried again and again, so an alarm is heard as soon as that is possible.

use std::cell::RefCell;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU32, Ordering};
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use gst::prelude::*;
use gtk::glib;

pub const DEFAULT_SOUND: &str = "/usr/share/sounds/freedesktop/stereo/alarm-clock-elapsed.oga";

/// How long a sound file may take to start before the beep fills in.
const FILE_WAIT: Duration = Duration::from_secs(2);
/// How long nothing may be heard before [play]'s `silent` is called.
const SILENCE_S: u32 = 3;
/// The sound output takes a piece of sound several times a second. When it takes none for this long, it has stopped.
const TAKES_MS: i64 = 1000;

/// What is asked of the thread that plays, and what it says back. Everything that touches the phone's sound service
/// is on that thread: a service that doesn't answer (just restarted, or stuck) holds a call for as long as it likes,
/// and the ringing window, its buttons and the vibration may not wait for that.
#[derive(Default)]
struct Ear {
    quit: AtomicBool,
    heard: AtomicBool,
    /// When the sound output last took a piece of sound (glib's monotonic time in ms).
    taken: Arc<AtomicI64>,
}

fn now_ms() -> i64 {
    glib::monotonic_time() / 1000
}

impl Ear {
    fn quit(&self) -> bool {
        self.quit.load(Ordering::SeqCst)
    }
    fn heard(&self, on: bool) {
        self.heard.store(on, Ordering::SeqCst);
    }
    /// It plays, and the sound output still takes it. (A sound service can also get stuck in the middle of an alarm:
    /// then the player says nothing at all.)
    fn sounds(&self) -> bool {
        self.heard.load(Ordering::SeqCst) && now_ms().saturating_sub(self.taken.load(Ordering::SeqCst)) < TAKES_MS
    }
    /// The sound output for a player, which tells when it takes something.
    fn output(&self, sink: &dyn Fn() -> Option<gst::Element>) -> Option<gst::Element> {
        let s = sink()?;
        let taken = self.taken.clone();
        match s.static_pad("sink") {
            Some(pad) => drop(pad.add_probe(gst::PadProbeType::BUFFER, move |_, _| {
                taken.store(now_ms(), Ordering::SeqCst);
                gst::PadProbeReturn::Ok
            })),
            // (It can't be told then: what the player says counts.)
            None => taken.store(i64::MAX, Ordering::SeqCst),
        }
        Some(s)
    }
}

thread_local! {
    static NOW: RefCell<Option<Now>> = const { RefCell::new(None) };
}

/// What plays now: the usual way, and the other one when nothing was heard of the first.
struct Now {
    ears: Vec<Arc<Ear>>,
    watch: glib::SourceId,
}

type Sink = fn() -> Option<gst::Element>;
/// The ways to make sound. The second goes past the PulseAudio part of the phone's sound service, in case only that
/// is stuck.
const WAYS: [Sink; 2] = [pulse, past_pulse];

/// How many threads are at it, those included that a sound service never let go of. (Only to tell their connections
/// apart: a new one doesn't wait behind one that hangs.)
static THREADS: AtomicU32 = AtomicU32::new(0);

fn pulse() -> Option<gst::Element> {
    let Ok(s) = gst::ElementFactory::make("pulsesink").build() else {
        return gst::ElementFactory::make("autoaudiosink").build().ok();
    };
    if let Ok(props) = "props,media.role=alarm".parse::<gst::Structure>() {
        s.set_property("stream-properties", props);
    }
    let n = THREADS.load(Ordering::SeqCst);
    if n > 1 {
        s.set_property("client-name", format!("ClockCtrl {n}"));
    }
    Some(s)
}

fn past_pulse() -> Option<gst::Element> {
    ["pipewiresink", "alsasink"].iter().find_map(|n| gst::ElementFactory::make(n).build().ok())
}

/// Plays [ringtone] (None: the default alarm sound, "": silent) until [stop], after [ready] said so (it isn't waited
/// for long). Returns at once. When there's no sound for a few seconds, the other way is tried next to it, and
/// [silent] is called, once.
pub fn play(ringtone: Option<&str>, gradual_seconds: i32, ready: Option<Receiver<()>>, silent: impl FnOnce() + 'static) {
    stop();
    if ringtone == Some("") {
        return;
    }
    let mut files: Vec<String> = ringtone.filter(|r| std::path::Path::new(r).is_file()).map(|r| r.to_string()).into_iter().collect();
    files.push(DEFAULT_SOUND.to_string());
    play_with(files, gradual_seconds, ready, silent, WAYS);
}

fn play_with(files: Vec<String>, gradual: i32, ready: Option<Receiver<()>>, silent: impl FnOnce() + 'static, ways: [Sink; 2]) {
    let first = thread(files.clone(), gradual, ready, ways[0]);
    let mut silent = Some(silent);
    let mut quiet_s = 0;
    let watch = glib::timeout_add_seconds_local(1, move || {
        NOW.with(|n| {
            let mut n = n.borrow_mut();
            let Some(now) = n.as_mut() else { return };
            let heard: Vec<bool> = now.ears.iter().map(|e| e.sounds()).collect();
            // One is enough: the other way ends when the usual one is there after all.
            if heard == [true, true] {
                now.ears.pop().inspect(|e| e.quit.store(true, Ordering::SeqCst));
            }
            quiet_s = if heard.contains(&true) { 0 } else { quiet_s + 1 };
            if quiet_s >= SILENCE_S && now.ears.len() == 1 {
                now.ears.push(thread(files.clone(), gradual, None, ways[1]));
            }
        });
        if quiet_s >= SILENCE_S
            && let Some(f) = silent.take()
        {
            f();
        }
        glib::ControlFlow::Continue
    });
    NOW.with(|n| n.replace(Some(Now { ears: vec![first], watch })));
}

fn thread(files: Vec<String>, gradual: i32, ready: Option<Receiver<()>>, sink: Sink) -> Arc<Ear> {
    let ear = Arc::new(Ear::default());
    let e = ear.clone();
    let _ = std::thread::Builder::new().name("ring".into()).spawn(move || {
        THREADS.fetch_add(1, Ordering::SeqCst);
        if let Some(r) = ready {
            let _ = r.recv_timeout(Duration::from_secs(1));
        }
        ring(&e, &files, gradual, &sink);
        THREADS.fetch_sub(1, Ordering::SeqCst);
    });
    ear
}

/// Until it's told to quit: the first of [files] that plays, else the beep. When the sound service is away
/// everything fails, so it goes round again until there's sound.
fn ring(ear: &Ear, files: &[String], gradual: i32, sink: &dyn Fn() -> Option<gst::Element>) {
    while !ear.quit() {
        for f in files {
            ring_file(ear, f, gradual, sink);
            ear.heard(false);
            if ear.quit() {
                return;
            }
        }
        if let Some(mut b) = Beep::start(ear, sink) {
            while !ear.quit() && b.goes_on(ear) {}
            ear.heard(false);
        }
        let wait = Instant::now();
        while !ear.quit() && wait.elapsed() < Duration::from_secs(1) {
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

/// Starts [e], unless it's told to quit while the sound service is being reached.
fn start(ear: &Ear, e: &gst::Element) -> bool {
    let ok = e.set_state(gst::State::Paused).is_ok() && !ear.quit() && e.set_state(gst::State::Playing).is_ok();
    if !ok {
        let _ = e.set_state(gst::State::Null);
    }
    ok
}

/// One sound file on a loop, from quiet to full over [gradual] seconds. Back when it's told to quit or it breaks.
fn ring_file(ear: &Ear, path: &str, gradual: i32, sink: &dyn Fn() -> Option<gst::Element>) {
    let Ok(pb) = gst::ElementFactory::make("playbin").build() else { return };
    let uri = glib::filename_to_uri(path, None).map(|u| u.to_string()).unwrap_or_default();
    pb.set_property("uri", &uri);
    if let Some(s) = ear.output(sink) {
        pb.set_property("audio-sink", &s);
    }
    // No video, ever.
    if let Ok(fake) = gst::ElementFactory::make("fakesink").build() {
        pb.set_property("video-sink", &fake);
    }
    pb.set_property("volume", if gradual > 0 { 0.05 } else { 1.0f64 });
    let Some(bus) = pb.bus() else { return };
    if !start(ear, &pb) {
        return;
    }
    let asked = Instant::now();
    let mut since: Option<Instant> = None;
    let mut full = gradual <= 0;
    let mut beep: Option<Beep> = None;
    let mut beeped = false;
    while !ear.quit() {
        use gst::MessageView;
        let msg = bus.timed_pop_filtered(gst::ClockTime::from_mseconds(50), &[gst::MessageType::Eos, gst::MessageType::Error, gst::MessageType::StateChanged]);
        match msg.as_ref().map(|m| m.view()) {
            Some(MessageView::Eos(_)) => {
                // On a loop.
                let _ = pb.seek_simple(gst::SeekFlags::FLUSH, gst::ClockTime::ZERO);
            }
            Some(MessageView::Error(_)) => break,
            Some(MessageView::StateChanged(s)) if since.is_none() && s.src().is_some_and(|x| x == &pb) && s.current() == gst::State::Playing => {
                beep = None;
                since = Some(Instant::now());
                ear.heard(true);
            }
            _ => {}
        }
        if let Some(t) = since.filter(|_| !full) {
            let v = (0.05 + t.elapsed().as_secs_f64() / gradual as f64).min(1.0);
            pb.set_property("volume", v);
            full = v >= 1.0;
        }
        if since.is_none() {
            // It takes its time: the beep until it's there.
            if !beeped && asked.elapsed() > FILE_WAIT {
                beeped = true;
                beep = Beep::start(ear, sink);
            }
            if beep.as_mut().is_some_and(|b| !b.goes_on(ear)) {
                break;
            }
        }
    }
    let _ = pb.set_state(gst::State::Null);
}

/// The built-in beep: 800 ms of tone every 1.5 s.
struct Beep {
    pipe: gst::Element,
    tone: gst::Element,
    bus: gst::Bus,
    since: Instant,
}

impl Beep {
    fn start(ear: &Ear, sink: &dyn Fn() -> Option<gst::Element>) -> Option<Beep> {
        let tone = gst::ElementFactory::make("audiotestsrc").property_from_str("wave", "sine").property("freq", 880.0f64).property("volume", 0.0f64).build().ok()?;
        let conv = gst::ElementFactory::make("audioconvert").build().ok()?;
        let out = ear.output(sink)?;
        let pipe = gst::Pipeline::new();
        pipe.add_many([&tone, &conv, &out]).ok()?;
        gst::Element::link_many([&tone, &conv, &out]).ok()?;
        let bus = pipe.bus()?;
        let pipe: gst::Element = pipe.upcast();
        start(ear, &pipe).then(|| Beep { pipe, tone, bus, since: Instant::now() })
    }

    /// The next 50 ms of it; false when it broke.
    fn goes_on(&mut self, ear: &Ear) -> bool {
        use gst::MessageView;
        if let Some(m) = self.bus.timed_pop_filtered(gst::ClockTime::from_mseconds(50), &[gst::MessageType::Error, gst::MessageType::StateChanged]) {
            match m.view() {
                MessageView::Error(_) => return false,
                MessageView::StateChanged(s) if s.src().is_some_and(|x| x == &self.pipe) && s.current() == gst::State::Playing => ear.heard(true),
                _ => {}
            }
        }
        self.tone.set_property("volume", if self.since.elapsed().as_millis() % 1500 < 800 { 0.7f64 } else { 0.0 });
        true
    }
}

impl Drop for Beep {
    fn drop(&mut self) {
        let _ = self.pipe.set_state(gst::State::Null);
    }
}

/// Doesn't wait: the sound is gone within a tenth of a second. A thread that hangs is left alone, and ends when the
/// sound service lets go of it.
pub fn stop() {
    if let Some(now) = NOW.with(|n| n.borrow_mut().take()) {
        now.watch.remove();
        for e in now.ears {
            e.quit.store(true, Ordering::SeqCst);
        }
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

#[cfg(test)]
mod tests {
    use super::*;
    /// Rings without a file, with the [n]th sink from [make]; true when it was heard within 8 s. Ends by quitting.
    fn heard(make: impl Fn(u32) -> Option<gst::Element> + Send + 'static) -> bool {
        let ear = Arc::new(Ear::default());
        let (e, n) = (ear.clone(), AtomicU32::new(0));
        let t = std::thread::spawn(move || ring(&e, &[], 0, &|| make(n.fetch_add(1, Ordering::SeqCst))));
        let asked = Instant::now();
        while !ear.heard.load(Ordering::SeqCst) && asked.elapsed() < Duration::from_secs(8) {
            std::thread::sleep(Duration::from_millis(20));
        }
        let was = ear.heard.load(Ordering::SeqCst);
        ear.quit.store(true, Ordering::SeqCst);
        t.join().unwrap();
        was
    }

    #[test]
    fn sound_that_comes_back_is_heard() {
        gst::init().unwrap();
        if gst::ElementFactory::find("audiotestsrc").is_none() || gst::ElementFactory::find("fakesink").is_none() {
            eprintln!("not run: GStreamer's test elements are missing");
            return;
        }
        let works = || gst::ElementFactory::make("fakesink").property("sync", true).build().ok();
        let refuses = || gst::ElementFactory::make("fakesink").property_from_str("state-error", "null-to-ready").build().ok();
        assert!(heard(move |_| works()));
        assert!(heard(move |n| if n < 3 { refuses() } else { works() }), "the service is back after three tries");
        // Told to stop while the service still held it: it never starts.
        let ear = Arc::new(Ear::default());
        let e = ear.clone();
        let t = std::thread::spawn(move || {
            ring(&e, &[], 0, &|| {
                std::thread::sleep(Duration::from_millis(400));
                gst::ElementFactory::make("fakesink").property("sync", true).build().ok()
            })
        });
        std::thread::sleep(Duration::from_millis(100));
        ear.quit.store(true, Ordering::SeqCst);
        t.join().unwrap();
        assert!(!ear.heard.load(Ordering::SeqCst));
    }

    static LET_GO: AtomicBool = AtomicBool::new(false);
    static TOLD: AtomicU32 = AtomicU32::new(0);

    fn hangs() -> Option<gst::Element> {
        while !LET_GO.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(20));
        }
        None
    }
    fn works() -> Option<gst::Element> {
        gst::ElementFactory::make("fakesink").property("sync", true).build().ok()
    }

    static STUCK: AtomicBool = AtomicBool::new(false);
    /// Plays, until it's stuck with a piece of sound.
    fn stalls() -> Option<gst::Element> {
        let s = works()?;
        s.static_pad("sink")?.add_probe(gst::PadProbeType::BUFFER, |_, _| {
            while STUCK.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(20));
            }
            gst::PadProbeReturn::Ok
        });
        Some(s)
    }

    /// Runs the main loop for [s] seconds, or until [until].
    fn run_for(s: f64, until: impl Fn() -> bool) -> bool {
        let t = Instant::now();
        while t.elapsed().as_secs_f64() < s {
            glib::MainContext::default().iteration(false);
            if until() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        false
    }
    fn ears() -> Vec<bool> {
        NOW.with(|n| n.borrow().as_ref().map(|n| n.ears.iter().map(|e| e.sounds()).collect()).unwrap_or_default())
    }

    #[test]
    fn a_sound_service_that_never_answers_holds_nothing_up() {
        gst::init().unwrap();
        if gst::ElementFactory::find("audiotestsrc").is_none() || gst::ElementFactory::find("fakesink").is_none() {
            return;
        }
        let main = glib::MainContext::default();
        let _main = main.acquire().unwrap();
        let told = || {
            TOLD.fetch_add(1, Ordering::SeqCst);
        };
        let quick = |f: &dyn Fn()| {
            let t = Instant::now();
            f();
            assert!(t.elapsed() < Duration::from_millis(100), "it waited {:?}", t.elapsed());
        };
        // Both ways hang: starting and stopping return at once, and it's said once that nothing is heard.
        quick(&|| play_with(vec![], 0, None, told, [hangs, hangs]));
        run_for(6.0, || false);
        assert_eq!((ears(), TOLD.load(Ordering::SeqCst)), (vec![false, false], 1));
        quick(&stop);
        // The next alarm, while those still hang: the first way hangs again, the other one is heard.
        quick(&|| play_with(vec![], 0, None, told, [hangs, works]));
        assert!(run_for(8.0, || ears() == [false, true]));
        assert_eq!(TOLD.load(Ordering::SeqCst), 2);
        quick(&stop);
        // And one after that with a service that works again: only the usual way, and nothing is said.
        quick(&|| play_with(vec![], 0, None, told, [works, works]));
        run_for(4.5, || false);
        assert_eq!((ears(), TOLD.load(Ordering::SeqCst)), (vec![true], 2));
        quick(&stop);
        assert!(ears().is_empty());
        LET_GO.store(true, Ordering::SeqCst);
        assert!(run_for(5.0, || THREADS.load(Ordering::SeqCst) == 0), "every thread ends once it is let go");
        // It is heard, and then the service gets stuck: said once, and the other way is tried.
        let ringing = || play_with(vec![], 0, None, told, [stalls, works]);
        quick(&ringing);
        assert!(run_for(3.0, || ears() == [true]));
        run_for(4.5, || false);
        assert_eq!((ears(), TOLD.load(Ordering::SeqCst)), (vec![true], 2));
        STUCK.store(true, Ordering::SeqCst);
        assert!(run_for(7.0, || TOLD.load(Ordering::SeqCst) == 3), "nobody noticed");
        assert!(run_for(3.0, || ears() == [false, true]));
        run_for(4.0, || false);
        assert_eq!(TOLD.load(Ordering::SeqCst), 3);
        // It goes on after all: the usual way alone again.
        STUCK.store(false, Ordering::SeqCst);
        assert!(run_for(4.0, || ears() == [true]));
        quick(&stop);
        assert!(run_for(5.0, || THREADS.load(Ordering::SeqCst) == 0));
        // A file of a third of a second on a loop: heard all the time.
        if gst::ElementFactory::find("playbin").is_none() || gst::ElementFactory::find("wavparse").is_none() {
            eprintln!("not run: a short file");
            return;
        }
        let file = std::env::temp_dir().join(format!("clockctrl-short-{}.wav", std::process::id()));
        let n: u32 = 8000 / 3 * 2;
        let mut wav = b"RIFF".to_vec();
        wav.extend((36 + n).to_le_bytes());
        wav.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
        wav.extend(8000u32.to_le_bytes());
        wav.extend(16000u32.to_le_bytes());
        wav.extend(b"\x02\0\x10\0data");
        wav.extend(n.to_le_bytes());
        wav.resize(wav.len() + n as usize, 0);
        std::fs::write(&file, wav).unwrap();
        quick(&|| play_with(vec![file.to_string_lossy().into_owned()], 0, None, told, [works, works]));
        let began = run_for(3.0, || ears() == [true]);
        let broke = run_for(6.0, || ears() != [true]);
        quick(&stop);
        let _ = std::fs::remove_file(&file);
        assert!(began && !broke);
        assert_eq!(TOLD.load(Ordering::SeqCst), 3);
        assert!(run_for(5.0, || THREADS.load(Ordering::SeqCst) == 0));
    }
}
