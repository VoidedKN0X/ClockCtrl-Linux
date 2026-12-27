// SPDX-License-Identifier: GPL-3.0-only
//! The vibration of an alarm or a finished timer: at full strength, in a pattern of its own (feedbackd's Vibrate,
//! from 0.8). feedbackd plays a pattern once and to its end, also when the app is gone, so it's asked for one short
//! round after the other. Where that isn't possible (the phone is on silent, something else vibrates, an older
//! feedbackd, no answer) it's feedbackd's own signal for an alarm.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gtk::prelude::*;
use gtk::{gio, glib};

use crate::svc::feedback::args;

const NAME: &str = "org.sigxcpu.Feedback";
const PATH: &str = "/org/sigxcpu/Feedback";
const HAPTIC: &str = "org.sigxcpu.Feedback.Haptic";

/// Three short beats and a long one: how strong (0 to 1), and for how many ms. feedbackd takes 10 of these at most.
/// The pause at the end lets the next round follow without cutting this one short.
const ROUND: [(f64, u32); 8] = [(1.0, 200), (0.0, 100), (1.0, 200), (0.0, 100), (1.0, 200), (0.0, 100), (1.0, 1000), (0.0, 400)];

/// A "no" may come from the short tick of a button: asked once more after this.
const AGAIN: Duration = Duration::from_millis(300);
/// How long feedbackd's own signal goes on before the pattern is tried again (a call may be over by then).
const SIGNAL: Duration = Duration::from_secs(30);
/// How long feedbackd has to answer.
const ANSWER_MS: i32 = 1500;

fn round() -> Duration {
    Duration::from_millis(ROUND.iter().map(|(_, ms)| u64::from(*ms)).sum())
}

/// What to do next, in this order.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Do {
    /// Ask for one round.
    Round,
    /// End the round that runs, or that is still on its way to feedbackd.
    Quiet,
    /// Start feedbackd's own signal.
    Signal,
    End(u32),
    Wait(Duration),
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Now {
    Pattern,
    /// feedbackd's own signal, with its number once that is known. `last`: the pattern isn't tried again.
    Signal { id: Option<u32>, last: bool },
    Ended,
}

/// What rings now, without the bus.
struct Steps {
    now: Now,
    /// "No" was the last answer.
    refused: bool,
}

impl Steps {
    fn new() -> Steps {
        Steps { now: Now::Pattern, refused: false }
    }

    /// feedbackd's answer to a round; none when it doesn't answer or doesn't know the question.
    fn answered(&mut self, yes: Option<bool>) -> Vec<Do> {
        if self.now != Now::Pattern {
            return vec![];
        }
        match yes {
            Some(true) => {
                self.refused = false;
                vec![Do::Wait(round())]
            }
            Some(false) if !self.refused => {
                self.refused = true;
                vec![Do::Wait(AGAIN)]
            }
            Some(false) => {
                self.now = Now::Signal { id: None, last: false };
                vec![Do::Signal, Do::Wait(SIGNAL)]
            }
            // The round may still be on its way: not both, and the signal isn't given while something vibrates.
            None => {
                self.now = Now::Signal { id: None, last: true };
                vec![Do::Quiet, Do::Signal]
            }
        }
    }

    /// The number of a signal that was started. One that isn't wanted any more is ended.
    fn started(&mut self, n: u32) -> Vec<Do> {
        match &mut self.now {
            Now::Signal { id: id @ None, .. } => {
                *id = Some(n);
                vec![]
            }
            _ => vec![Do::End(n)],
        }
    }

    /// The wait is over.
    fn waited(&mut self) -> Vec<Do> {
        match self.now {
            Now::Pattern => vec![Do::Round],
            Now::Signal { id: Some(n), last: false } => {
                self.now = Now::Pattern;
                vec![Do::End(n), Do::Round]
            }
            // (Its number isn't there yet: a little later.)
            Now::Signal { last: false, .. } => vec![Do::Wait(SIGNAL)],
            Now::Signal { .. } | Now::Ended => vec![],
        }
    }

    fn stop(&mut self) -> Vec<Do> {
        match std::mem::replace(&mut self.now, Now::Ended) {
            Now::Pattern => vec![Do::Quiet],
            Now::Signal { id: Some(n), .. } => vec![Do::End(n)],
            Now::Signal { .. } | Now::Ended => vec![],
        }
    }
}

struct Inner {
    steps: Steps,
    until: Instant,
    bus: Option<gio::DBusConnection>,
    wait: Option<glib::SourceId>,
}

/// Vibrates until it's dropped, or its time is up.
pub struct Vibration(Rc<RefCell<Inner>>);

impl Vibration {
    /// `seconds` is the longest it lasts. Nothing waits for feedbackd.
    pub fn start(seconds: i32) -> Vibration {
        let inner = Rc::new(RefCell::new(Inner { steps: Steps::new(), until: Instant::now() + Duration::from_secs(seconds.max(0) as u64), bus: None, wait: None }));
        let i = inner.clone();
        gio::bus_get(gio::BusType::Session, gio::Cancellable::NONE, move |bus| {
            let Ok(bus) = bus else { return };
            if i.borrow().steps.now == Now::Ended {
                return;
            }
            i.borrow_mut().bus = Some(bus);
            carry_out(&i, vec![Do::Round]);
        });
        Vibration(inner)
    }
}

impl Drop for Vibration {
    fn drop(&mut self) {
        if let Some(w) = self.0.borrow_mut().wait.take() {
            w.remove();
        }
        let what = self.0.borrow_mut().steps.stop();
        carry_out(&self.0, what);
    }
}

fn carry_out(inner: &Rc<RefCell<Inner>>, what: Vec<Do>) {
    let Some(bus) = inner.borrow().bus.clone() else { return };
    let none = gio::Cancellable::NONE;
    let flags = gio::DBusCallFlags::NONE;
    for d in what {
        let i = inner.clone();
        match d {
            Do::Round => bus.call(Some(NAME), PATH, HAPTIC, "Vibrate", Some(&(crate::APP_ID, ROUND.to_vec()).to_variant()), None, flags, ANSWER_MS, none, move |r| {
                let yes = r.ok().and_then(|v| v.get::<(bool,)>()).map(|(y,)| y);
                let next = i.borrow_mut().steps.answered(yes);
                carry_out(&i, next);
            }),
            Do::Quiet => bus.call(Some(NAME), PATH, HAPTIC, "Vibrate", Some(&(crate::APP_ID, Vec::<(f64, u32)>::new()).to_variant()), None, flags, 5000, none, |_| {}),
            Do::Signal => {
                let left = inner.borrow().until.saturating_duration_since(Instant::now()).as_secs().max(1) as i32;
                let a = args(crate::APP_ID, "alarm-clock-elapsed", &[("profile", "quiet".to_variant()), ("important", true.to_variant())], left);
                bus.call(Some(NAME), PATH, NAME, "TriggerFeedback", Some(&a), None, flags, 5000, none, move |r| match r.map(|v| v.get::<(u32,)>()) {
                    Ok(Some((n,))) => {
                        let next = i.borrow_mut().steps.started(n);
                        carry_out(&i, next);
                    }
                    Ok(None) => {}
                    Err(e) => eprintln!("feedbackd: {}", e.message()),
                });
            }
            Do::End(n) => bus.call(Some(NAME), PATH, NAME, "EndFeedback", Some(&(n,).to_variant()), None, flags, 5000, none, |_| {}),
            Do::Wait(long) => {
                let w = glib::timeout_add_local_once(long, move || {
                    let next = {
                        let mut x = i.borrow_mut();
                        x.wait = None;
                        if Instant::now() < x.until { x.steps.waited() } else { x.steps.stop() }
                    };
                    carry_out(&i, next);
                });
                inner.borrow_mut().wait = Some(w);
            }
        }
    }
}

#[cfg(test)]
#[test]
fn feedbackd_takes_this_pattern() {
    let v = (crate::APP_ID, ROUND.to_vec()).to_variant();
    assert_eq!(v.type_().as_str(), "(sa(du))");
    assert_eq!((crate::APP_ID, Vec::<(f64, u32)>::new()).to_variant().type_().as_str(), "(sa(du))");
    // feedbackd drops what comes after the tenth, and shortens what is longer than 10 s.
    assert!(ROUND.len() <= 10 && ROUND.iter().all(|(m, ms)| (0.0..=1.0).contains(m) && *ms <= 10_000));
    assert_eq!(ROUND.last().unwrap().0, 0.0);
    // It plays on for at most this long when the app is gone.
    assert!(round() < Duration::from_secs(3));
}

#[cfg(test)]
#[test]
fn never_two_vibrations_and_never_none() {
    use Do::*;
    // Round after round.
    let mut s = Steps::new();
    for _ in 0..3 {
        assert_eq!(s.answered(Some(true)), [Wait(round())]);
        assert_eq!(s.waited(), [Round]);
    }
    assert_eq!(s.stop(), [Quiet]);
    // A late answer, or a wait that had just ended, starts nothing more.
    assert_eq!(s.answered(Some(true)), []);
    assert_eq!(s.answered(None), []);
    assert_eq!(s.waited(), []);
    assert_eq!(s.stop(), []);

    // One "no" (the tick of a button): asked again. A second one: feedbackd's own signal, later the pattern again.
    let mut s = Steps::new();
    assert_eq!(s.answered(Some(false)), [Wait(AGAIN)]);
    assert_eq!(s.waited(), [Round]);
    assert_eq!(s.answered(Some(false)), [Signal, Wait(SIGNAL)]);
    assert_eq!(s.started(7), []);
    assert_eq!(s.waited(), [End(7), Round]);
    // Still "no": the signal at once.
    assert_eq!(s.answered(Some(false)), [Signal, Wait(SIGNAL)]);
    assert_eq!(s.started(8), []);
    assert_eq!(s.waited(), [End(8), Round]);
    assert_eq!(s.answered(Some(true)), [Wait(round())]);
    assert_eq!(s.stop(), [Quiet]);

    // No answer, or no such interface: the signal for the whole time, after the round on its way is called off.
    let mut s = Steps::new();
    assert_eq!(s.answered(None), [Quiet, Signal]);
    assert_eq!(s.started(9), []);
    assert_eq!(s.waited(), []);
    assert_eq!(s.stop(), [End(9)]);

    // Stopped before the signal's number is there: it's ended when it comes.
    let mut s = Steps::new();
    s.answered(None);
    assert_eq!(s.stop(), []);
    assert_eq!(s.started(10), [End(10)]);
}
