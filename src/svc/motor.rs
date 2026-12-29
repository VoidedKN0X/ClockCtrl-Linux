// SPDX-License-Identifier: GPL-3.0-only
//! The vibration motor's overall strength. feedbackd sets it to 75 % when it opens the motor, and every vibration is
//! a part of that: "full" is three quarters. While an alarm or timer rings it's 100 %, then feedbackd's 75 % again.
//! Only the motor that feedbackd uses itself is touched (never a game controller's), which the phone lets the user
//! who is logged in do. Where that isn't possible nothing changes.

use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;

const EV_FF: u16 = 0x15;
const FF_GAIN: u16 = 0x60;
const FULL: i32 = 0xFFFF;
/// What feedbackd sets (fbd-dev-vibra.c).
const FEEDBACKD: i32 = 0xC000;

/// One `struct input_event`: the time (the kernel fills it in), type, code and value.
fn gain(value: i32) -> Vec<u8> {
    let mut e = vec![0u8; std::mem::size_of::<libc::timeval>()];
    e.extend(EV_FF.to_ne_bytes());
    e.extend(FF_GAIN.to_ne_bytes());
    e.extend(value.to_ne_bytes());
    e
}

/// udev's notes on a device say that feedbackd uses it as the motor.
fn is_motor(notes: &str) -> bool {
    notes.lines().any(|l| l == "E:FEEDBACKD_TYPE=vibra")
}

fn open() -> Option<File> {
    fs::read_dir("/sys/class/input").ok()?.flatten().find_map(|d| {
        let name = d.file_name().into_string().ok().filter(|n| n.starts_with("event"))?;
        let number = fs::read_to_string(d.path().join("dev")).ok()?;
        let notes = fs::read_to_string(format!("/run/udev/data/c{}", number.trim())).ok()?;
        if !is_motor(&notes) {
            return None;
        }
        OpenOptions::new().write(true).custom_flags(libc::O_NONBLOCK | libc::O_CLOEXEC).open(format!("/dev/input/{name}")).ok()
    })
}

/// The motor at 100 % until this is dropped.
pub struct Full(File);

impl Full {
    pub fn start() -> Option<Full> {
        let mut motor = open()?;
        match motor.write_all(&gain(FULL)) {
            Ok(()) => Some(Full(motor)),
            Err(e) => {
                eprintln!("clockctrl: the vibration motor stays at its usual strength: {e}");
                None
            }
        }
    }
}

/// At a start, while nothing rings: feedbackd's strength again, in case ClockCtrl was cut off while it rang.
pub fn rest() {
    if let Some(mut motor) = open() {
        let _ = motor.write_all(&gain(FEEDBACKD));
    }
}

impl Drop for Full {
    fn drop(&mut self) {
        let _ = self.0.write_all(&gain(FEEDBACKD));
    }
}

#[cfg(test)]
#[test]
fn the_kernel_takes_this_event() {
    let e = gain(FULL);
    assert_eq!(e.len(), std::mem::size_of::<libc::input_event>());
    assert_eq!(&e[e.len() - 8..], [0x15, 0, 0x60, 0, 0xFF, 0xFF, 0, 0]);
    assert_eq!(&gain(FEEDBACKD)[e.len() - 4..], [0, 0xC0, 0, 0]);
}

#[cfg(test)]
#[test]
fn only_feedbackds_motor() {
    assert!(is_motor("I:123\nE:ID_INPUT=1\nE:FEEDBACKD_TYPE=vibra\nG:uaccess\n"));
    assert!(!is_motor("I:123\nE:ID_INPUT=1\nE:ID_INPUT_JOYSTICK=1\n"));
    assert!(!is_motor("E:FEEDBACKD_TYPE=alert-slider\n"));
}
