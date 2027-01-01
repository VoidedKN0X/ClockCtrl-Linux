// SPDX-License-Identifier: GPL-3.0-only
//! The panel over the login screen while something rings: the time and one or two big buttons. A plain Wayland surface
//! on the topmost layer, on a thread of its own that ends with it. It never asks for the keyboard, so typing goes on to
//! the login screen, and nothing stays behind when it's gone.

use std::io::{Read, Write};
use std::os::fd::{AsFd, AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::net::UnixStream;
use std::time::{Duration, Instant};

use gtk::{cairo, pango};
use wayland_client::protocol::{wl_buffer, wl_callback, wl_compositor, wl_output, wl_pointer, wl_registry, wl_seat, wl_shm, wl_shm_pool, wl_surface, wl_touch};
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle, WEnum, delegate_noop};
use wayland_protocols_wlr::layer_shell::v1::client::{zwlr_layer_shell_v1 as shell, zwlr_layer_surface_v1 as layer};

/// What the panel says.
#[derive(Clone, Debug)]
pub struct Look {
    pub title: String,
    pub snooze: Option<String>,
    pub stop: Option<String>,
    /// The time as it's written now.
    pub time: fn(bool) -> String,
    pub h24: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Press {
    Snooze,
    Stop,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Rect {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

impl Rect {
    fn has(&self, (x, y): (f64, f64)) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }
}

/// A finger that was on its way to something else when the panel came doesn't press anything.
const EARLY: Duration = Duration::from_millis(500);
/// Made again at most this often.
const AGAIN: Duration = Duration::from_secs(1);
/// The newest surface of a layer lies on top, so a login screen that is made anew covers the panel. Then a new panel takes
/// the old one's place, without a gap in between, this many seconds after it's noticed. (Not all the time: the login
/// screen's power menu with its emergency call has to be able to lie on top.)
const ON_TOP: [u64; 4] = [0, 1, 3, 6];

const GROUND: (f64, f64, f64) = (0.055, 0.075, 0.075);
const TEXT: (f64, f64, f64) = (0.93, 0.95, 0.95);
const MUTED: (f64, f64, f64) = (0.70, 0.75, 0.74);
const ACCENT: (f64, f64, f64) = (0.50, 0.84, 0.80);
const ON_ACCENT: (f64, f64, f64) = (0.0, 0.22, 0.20);
const RAISED: (f64, f64, f64) = (0.15, 0.19, 0.19);

/// Shows until it's dropped.
pub struct Panel {
    /// A byte: lie on top again. Closed: go away.
    tell: UnixStream,
}

impl Panel {
    /// The login screen was started (again).
    pub fn on_top(&self) {
        let _ = (&self.tell).write(b"t");
    }
}

/// [pressed] is called on the panel's thread. [gone] when it can't be shown (any more).
pub fn show(look: Look, pressed: impl Fn(Press) + Send + 'static, gone: impl FnOnce(String) + Send + 'static) -> Option<Panel> {
    let (tell, told) = UnixStream::pair().ok()?;
    told.set_nonblocking(true).ok()?;
    std::thread::Builder::new()
        .name("panel".into())
        .spawn(move || {
            if let Err(e) = run(&look, &told, &pressed) {
                gone(e);
            }
        })
        .ok()?;
    Some(Panel { tell })
}

type R<T> = Result<T, String>;

fn text<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

fn run(look: &Look, told: &UnixStream, pressed: &dyn Fn(Press)) -> R<()> {
    let conn = Connection::connect_to_env().map_err(text)?;
    let mut queue = conn.new_event_queue::<Screen>();
    let qh = queue.handle();
    conn.display().get_registry(&qh, ());
    let mut s = Screen::new(look.clone());
    queue.roundtrip(&mut s).map_err(text)?;
    if s.shell.is_none() || s.compositor.is_none() || s.shm.is_none() {
        return Err("no layers on this screen".into());
    }
    let mut made: Option<Instant> = None;
    let mut shown = String::new();
    loop {
        // (The first time, or its screen went away.)
        if s.on.is_none() && made.is_none_or(|t| t.elapsed() >= AGAIN) {
            made = Some(Instant::now());
            s.make(&qh);
        } else if s.ready && s.old.is_none() && s.down.is_none() && s.tops.iter().any(|t| *t <= Instant::now()) {
            s.tops.retain(|t| *t > Instant::now());
            made = Some(Instant::now());
            s.old = s.on.take();
            s.ready = false;
            s.make(&qh);
        }
        // (A finger that went down on the old one is still told to that one.)
        if s.ready && !s.dirty && s.down.is_none() {
            s.old_away();
        }
        let time = (look.time)(look.h24);
        if time != shown {
            shown = time;
            s.dirty = true;
        }
        if s.dirty && s.ready {
            s.draw(&qh)?;
        }
        if let Some(p) = s.press.take() {
            pressed(p);
        }
        queue.dispatch_pending(&mut s).map_err(text)?;
        queue.flush().map_err(text)?;
        if s.dirty && s.ready || s.press.is_some() {
            continue;
        }
        let Some(guard) = queue.prepare_read() else { continue };
        let mut fds = [libc::pollfd { fd: guard.connection_fd().as_raw_fd(), events: libc::POLLIN, revents: 0 }, libc::pollfd { fd: told.as_raw_fd(), events: libc::POLLIN, revents: 0 }];
        let n = unsafe { libc::poll(fds.as_mut_ptr(), 2, 1000) };
        if n < 0 && std::io::Error::last_os_error().kind() != std::io::ErrorKind::Interrupted {
            return Err(text(std::io::Error::last_os_error()));
        }
        if n > 0 && fds[1].revents != 0 {
            match (&*told).read(&mut [0u8; 1]) {
                // The other end was dropped: the panel goes.
                Ok(0) => {
                    drop(guard);
                    s.take_down();
                    let _ = conn.flush();
                    return Ok(());
                }
                Ok(_) => s.on_top(),
                Err(_) => {}
            }
        }
        if n > 0 && fds[0].revents != 0 {
            guard.read().map_err(text)?;
            queue.dispatch_pending(&mut s).map_err(text)?;
        }
    }
}

/// A surface with the panel on it.
type Shown = (wl_surface::WlSurface, layer::ZwlrLayerSurfaceV1);

struct Screen {
    look: Look,
    compositor: Option<wl_compositor::WlCompositor>,
    shm: Option<wl_shm::WlShm>,
    shell: Option<shell::ZwlrLayerShellV1>,
    /// Each output and its scale.
    outputs: Vec<(wl_output::WlOutput, u32, i32)>,
    on: Option<Shown>,
    /// The one before, until the new one shows.
    old: Option<Shown>,
    /// In the screen's own units, once it's known.
    size: Option<(i32, i32)>,
    /// The surface may be drawn on: it was told its size.
    ready: bool,
    since: Instant,
    /// When a new panel is to take this one's place.
    tops: Vec<Instant>,
    dirty: bool,
    /// The finger or button that is down: which finger, on what, and where it is now.
    down: Option<(i32, Press, (f64, f64))>,
    pointer: (f64, f64),
    press: Option<Press>,
}

fn end((surface, l): Shown) {
    l.destroy();
    surface.destroy();
}

const MOUSE: i32 = -1;

impl Screen {
    fn new(look: Look) -> Screen {
        Screen { look, compositor: None, shm: None, shell: None, outputs: vec![], on: None, old: None, size: None, ready: false, tops: vec![], since: Instant::now(), dirty: false, down: None, pointer: (0.0, 0.0), press: None }
    }

    fn make(&mut self, qh: &QueueHandle<Screen>) {
        let (Some(c), Some(sh)) = (&self.compositor, &self.shell) else { return };
        let surface = c.create_surface(qh, ());
        let l = sh.get_layer_surface(&surface, None, shell::Layer::Overlay, "clockctrl".into(), qh, ());
        l.set_anchor(layer::Anchor::Top | layer::Anchor::Bottom | layer::Anchor::Left | layer::Anchor::Right);
        // Over the bars too.
        l.set_exclusive_zone(-1);
        l.set_keyboard_interactivity(layer::KeyboardInteractivity::None);
        surface.commit();
        self.on = Some((surface, l));
    }

    fn on_top(&mut self) {
        self.tops = ON_TOP.iter().map(|s| Instant::now() + Duration::from_secs(*s)).collect();
    }

    fn old_away(&mut self) {
        if let Some(old) = self.old.take() {
            end(old);
        }
    }

    fn take_down(&mut self) {
        self.old_away();
        if let Some(on) = self.on.take() {
            end(on);
        }
        self.size = None;
        self.ready = false;
        self.down = None;
    }

    fn scale(&self) -> i32 {
        self.outputs.iter().map(|o| o.2).max().unwrap_or(1).clamp(1, 4)
    }

    /// The buttons at this size: Snooze first, Stop second.
    fn buttons(&self) -> Vec<(Press, Rect)> {
        let Some((w, h)) = self.size else { return vec![] };
        let what: Vec<Press> = [self.look.snooze.is_some().then_some(Press::Snooze), self.look.stop.is_some().then_some(Press::Stop)].into_iter().flatten().collect();
        what.iter().copied().zip(places(w as f64, h as f64, what.len()).1).collect()
    }

    fn begin(&mut self, finger: i32, at: (f64, f64)) {
        if self.down.is_none() && self.since.elapsed() >= EARLY {
            self.down = self.buttons().into_iter().find(|(_, r)| r.has(at)).map(|(p, _)| (finger, p, at));
            self.dirty |= self.down.is_some();
        }
    }

    fn end(&mut self, finger: i32) {
        if let Some((_, p, at)) = self.down.take_if(|d| d.0 == finger) {
            self.dirty = true;
            if self.buttons().iter().any(|(q, r)| *q == p && r.has(at)) {
                self.press = Some(p);
            }
        }
    }

    fn draw(&mut self, qh: &QueueHandle<Screen>) -> R<()> {
        self.dirty = false;
        let (Some((w, h)), Some(shm), Some((surface, _))) = (self.size, &self.shm, &self.on) else { return Ok(()) };
        let k = self.scale();
        let (bw, bh) = (w * k, h * k);
        let mut image = cairo::ImageSurface::create(cairo::Format::Rgb24, bw, bh).map_err(text)?;
        {
            let cr = cairo::Context::new(&image).map_err(text)?;
            cr.scale(k as f64, k as f64);
            paint(&cr, (w as f64, h as f64), &self.look, &self.buttons(), self.down.map(|d| d.1)).map_err(text)?;
        }
        image.flush();
        let stride = image.stride();
        let data = image.data().map_err(text)?;
        let file = memory(&data).map_err(text)?;
        let pool = shm.create_pool(file.as_fd(), stride * bh, qh, ());
        let buffer = pool.create_buffer(0, bw, bh, stride, wl_shm::Format::Xrgb8888, qh, ());
        pool.destroy();
        if surface.version() >= 3 {
            surface.set_buffer_scale(k);
        }
        surface.attach(Some(&buffer), 0, 0);
        surface.damage(0, 0, w, h);
        surface.commit();
        Ok(())
    }
}

/// A piece of memory the screen can read.
fn memory(data: &[u8]) -> std::io::Result<OwnedFd> {
    use std::io::Write;
    let fd = unsafe { libc::memfd_create(c"clockctrl".as_ptr(), libc::MFD_CLOEXEC) };
    if fd < 0 {
        return Err(std::io::Error::last_os_error());
    }
    let mut f = unsafe { std::fs::File::from_raw_fd(fd) };
    f.write_all(data)?;
    Ok(f.into())
}

/// Where everything goes on a screen of this size: the room for the time and the title, and the buttons. On a phone on
/// its side the buttons are next to the time.
fn places(w: f64, h: f64, buttons: usize) -> (Rect, Vec<Rect>) {
    const EDGE: f64 = 24.0;
    const GAP: f64 = 16.0;
    let n = buttons.max(1) as f64;
    if w > h {
        let half = (w - 2.0 * EDGE - GAP) / 2.0;
        let bh = ((h - 2.0 * EDGE - GAP * (n - 1.0)) / n).min(120.0);
        let top = (h - bh * n - GAP * (n - 1.0)) / 2.0;
        (Rect { x: EDGE, y: EDGE, w: half, h: h - 2.0 * EDGE }, (0..buttons).map(|i| Rect { x: EDGE + half + GAP, y: top + i as f64 * (bh + GAP), w: half, h: bh }).collect())
    } else {
        let bh = (h * 0.16).clamp(72.0, 132.0);
        let top = h - EDGE * 2.0 - bh * n - GAP * (n - 1.0);
        (Rect { x: EDGE, y: EDGE, w: w - 2.0 * EDGE, h: top - 2.0 * EDGE }, (0..buttons).map(|i| Rect { x: EDGE, y: top + i as f64 * (bh + GAP), w: w - 2.0 * EDGE, h: bh }).collect())
    }
}

/// [s] in the middle of [r], as large as [size] or as fits.
fn write(cr: &cairo::Context, s: &str, r: Rect, size: f64, bold: bool, c: (f64, f64, f64)) -> Result<(), cairo::Error> {
    let l = pangocairo::functions::create_layout(cr);
    let mut font = pango::FontDescription::from_string("sans-serif");
    font.set_weight(if bold { pango::Weight::Semibold } else { pango::Weight::Light });
    l.set_text(s);
    let mut size = size;
    let (w, h) = loop {
        font.set_absolute_size(size * f64::from(pango::SCALE));
        l.set_font_description(Some(&font));
        let (w, h) = l.pixel_size();
        let (w, h) = (f64::from(w), f64::from(h));
        if size <= 8.0 || w <= r.w && h <= r.h {
            break (w, h);
        }
        size *= 0.93;
    };
    cr.set_source_rgb(c.0, c.1, c.2);
    cr.move_to(r.x + (r.w - w) / 2.0, r.y + (r.h - h) / 2.0);
    pangocairo::functions::show_layout(cr, &l);
    cr.status()
}

fn paint(cr: &cairo::Context, (w, h): (f64, f64), look: &Look, buttons: &[(Press, Rect)], down: Option<Press>) -> Result<(), cairo::Error> {
    cr.set_source_rgb(GROUND.0, GROUND.1, GROUND.2);
    cr.paint()?;
    let (room, _) = places(w, h, buttons.len());
    let big = (room.h * 0.45).min(130.0);
    let small = (big * 0.3).clamp(16.0, 28.0);
    let top = room.y + (room.h - big * 1.3 - small * 1.6) / 2.0;
    write(cr, &(look.time)(look.h24), Rect { y: top, h: big * 1.3, ..room }, big, false, TEXT)?;
    write(cr, &look.title, Rect { y: top + big * 1.3, h: small * 1.6, ..room }, small, true, MUTED)?;
    for (p, r) in buttons {
        let (name, ground, ink) = match p {
            Press::Snooze => (&look.snooze, ACCENT, ON_ACCENT),
            Press::Stop => (&look.stop, RAISED, TEXT),
        };
        // Darker under the finger.
        let k = if down == Some(*p) { 0.8 } else { 1.0 };
        let (x, y, rw, rh, round) = (r.x, r.y, r.w, r.h, 30.0f64.min(r.h / 2.0));
        use std::f64::consts::{FRAC_PI_2, PI};
        cr.new_sub_path();
        cr.arc(x + rw - round, y + round, round, -FRAC_PI_2, 0.0);
        cr.arc(x + rw - round, y + rh - round, round, 0.0, FRAC_PI_2);
        cr.arc(x + round, y + rh - round, round, FRAC_PI_2, PI);
        cr.arc(x + round, y + round, round, PI, PI + FRAC_PI_2);
        cr.close_path();
        cr.set_source_rgb(ground.0 * k, ground.1 * k, ground.2 * k);
        cr.fill()?;
        write(cr, name.as_deref().unwrap_or_default(), Rect { x: r.x + 16.0, w: r.w - 32.0, ..*r }, 26.0, true, ink)?;
    }
    Ok(())
}

impl Dispatch<wl_registry::WlRegistry, ()> for Screen {
    fn event(s: &mut Self, r: &wl_registry::WlRegistry, e: wl_registry::Event, _: &(), _: &Connection, qh: &QueueHandle<Self>) {
        match e {
            wl_registry::Event::Global { name, interface, version } => match interface.as_str() {
                "wl_compositor" => s.compositor = Some(r.bind(name, version.min(4), qh, ())),
                "wl_shm" => s.shm = Some(r.bind(name, 1, qh, ())),
                "wl_seat" => drop(r.bind::<wl_seat::WlSeat, _, _>(name, version.min(5), qh, ())),
                "wl_output" => s.outputs.push((r.bind(name, version.min(3), qh, ()), name, 1)),
                "zwlr_layer_shell_v1" => s.shell = Some(r.bind(name, version.min(3), qh, ())),
                _ => {}
            },
            wl_registry::Event::GlobalRemove { name } => {
                s.outputs.retain(|o| o.1 != name);
                s.on_top();
            }
            _ => {}
        }
    }
}

impl Dispatch<wl_output::WlOutput, ()> for Screen {
    fn event(s: &mut Self, o: &wl_output::WlOutput, e: wl_output::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        match e {
            wl_output::Event::Scale { factor } => {
                if let Some(x) = s.outputs.iter_mut().find(|x| x.0 == *o) {
                    x.2 = factor;
                    s.dirty = true;
                }
            }
            // The screen changed: the login screen may be made anew for it.
            wl_output::Event::Done => s.on_top(),
            _ => {}
        }
    }
}

impl Dispatch<layer::ZwlrLayerSurfaceV1, ()> for Screen {
    fn event(s: &mut Self, l: &layer::ZwlrLayerSurfaceV1, e: layer::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if s.on.as_ref().is_none_or(|o| o.1 != *l) {
            return;
        }
        match e {
            layer::Event::Configure { serial, width, height } => {
                l.ack_configure(serial);
                let size = (width.clamp(1, 8192) as i32, height.clamp(1, 8192) as i32);
                s.ready = true;
                if s.size.is_none() {
                    s.since = Instant::now();
                }
                if s.size != Some(size) {
                    s.size = Some(size);
                    s.down = None;
                }
                s.dirty = true;
            }
            layer::Event::Closed => s.take_down(),
            _ => {}
        }
    }
}

impl Dispatch<wl_buffer::WlBuffer, ()> for Screen {
    fn event(_: &mut Self, b: &wl_buffer::WlBuffer, e: wl_buffer::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        // Each picture is drawn into memory of its own.
        if let wl_buffer::Event::Release = e {
            b.destroy();
        }
    }
}

impl Dispatch<wl_seat::WlSeat, ()> for Screen {
    fn event(_: &mut Self, seat: &wl_seat::WlSeat, e: wl_seat::Event, _: &(), _: &Connection, qh: &QueueHandle<Self>) {
        if let wl_seat::Event::Capabilities { capabilities: WEnum::Value(c) } = e {
            if c.contains(wl_seat::Capability::Touch) {
                seat.get_touch(qh, ());
            }
            if c.contains(wl_seat::Capability::Pointer) {
                seat.get_pointer(qh, ());
            }
        }
    }
}

impl Dispatch<wl_touch::WlTouch, ()> for Screen {
    fn event(s: &mut Self, _: &wl_touch::WlTouch, e: wl_touch::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        match e {
            wl_touch::Event::Down { id, x, y, surface, .. } if s.on.as_ref().is_some_and(|o| o.0 == surface) => s.begin(id, (x, y)),
            wl_touch::Event::Motion { id, x, y, .. } => {
                if let Some(d) = s.down.as_mut().filter(|d| d.0 == id) {
                    d.2 = (x, y);
                }
            }
            wl_touch::Event::Up { id, .. } => s.end(id),
            wl_touch::Event::Cancel => {
                s.down = None;
                s.dirty = true;
            }
            _ => {}
        }
    }
}

impl Dispatch<wl_pointer::WlPointer, ()> for Screen {
    fn event(s: &mut Self, _: &wl_pointer::WlPointer, e: wl_pointer::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        const LEFT: u32 = 0x110;
        match e {
            wl_pointer::Event::Enter { surface_x, surface_y, .. } | wl_pointer::Event::Motion { surface_x, surface_y, .. } => {
                s.pointer = (surface_x, surface_y);
                if let Some(d) = s.down.as_mut().filter(|d| d.0 == MOUSE) {
                    d.2 = s.pointer;
                }
            }
            wl_pointer::Event::Leave { .. } => {
                s.down = s.down.filter(|d| d.0 != MOUSE);
                s.dirty = true;
            }
            wl_pointer::Event::Button { button: LEFT, state: WEnum::Value(b), .. } => {
                if b == wl_pointer::ButtonState::Pressed { s.begin(MOUSE, s.pointer) } else { s.end(MOUSE) }
            }
            _ => {}
        }
    }
}

delegate_noop!(Screen: ignore wl_compositor::WlCompositor);
delegate_noop!(Screen: ignore wl_shm::WlShm);
delegate_noop!(Screen: ignore wl_shm_pool::WlShmPool);
delegate_noop!(Screen: ignore wl_surface::WlSurface);
delegate_noop!(Screen: ignore wl_callback::WlCallback);
delegate_noop!(Screen: ignore shell::ZwlrLayerShellV1);

#[cfg(test)]
mod tests {
    use super::*;

    fn now(_: bool) -> String {
        "12:38 p.m.".into()
    }

    #[test]
    fn everything_fits_and_nothing_overlaps() {
        for (w, h) in [(372, 828), (828, 372), (360, 640), (640, 360), (320, 480), (1280, 800)] {
            for n in [1, 2] {
                let (room, b) = places(w as f64, h as f64, n);
                assert_eq!(b.len(), n);
                for r in b.iter().chain([&room]) {
                    assert!(r.x >= 0.0 && r.y >= 0.0 && r.x + r.w <= w as f64 && r.y + r.h <= h as f64 && r.h >= 60.0, "{w}x{h} {n}: {r:?}");
                }
                for r in &b {
                    assert!(!(r.x < room.x + room.w && r.y < room.y + room.h), "{w}x{h} {n}: a button in the time's place");
                }
                if n == 2 {
                    assert!(b[0].y + b[0].h < b[1].y);
                }
            }
        }
    }

    #[test]
    fn only_a_whole_press_on_a_button_counts() {
        let mut s = Screen::new(Look { title: "Alarm".into(), snooze: Some("Snooze".into()), stop: Some("Stop".into()), time: now, h24: false });
        s.size = Some((372, 828));
        let b = s.buttons();
        let mid = |i: usize| (b[i].1.x + b[i].1.w / 2.0, b[i].1.y + b[i].1.h / 2.0);
        s.begin(0, mid(0));
        s.end(0);
        assert_eq!(s.press.take(), None, "too early");
        s.since = Instant::now() - EARLY;
        s.begin(0, mid(0));
        s.end(0);
        assert_eq!(s.press.take(), Some(Press::Snooze));
        // A second finger changes nothing.
        s.begin(1, mid(1));
        s.begin(2, mid(0));
        s.end(2);
        assert_eq!(s.press.take(), None);
        s.end(1);
        assert_eq!(s.press.take(), Some(Press::Stop));
        // Slid off it, or beside the buttons.
        s.begin(0, mid(1));
        s.down.as_mut().unwrap().2 = (5.0, 5.0);
        s.end(0);
        s.begin(0, (5.0, 5.0));
        s.end(0);
        assert_eq!(s.press.take(), None);
        // With a sum there is only Snooze.
        s.look.stop = None;
        assert_eq!(s.buttons().iter().map(|b| b.0).collect::<Vec<_>>(), [Press::Snooze]);
    }
}
