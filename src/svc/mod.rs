// SPDX-License-Identifier: GPL-3.0-only
//! What runs whether or not the window is open: scheduling, ringing, notifications.
// (Shared by the Ctrl apps: ClockCtrl only uses how its question is put together.)
#[allow(dead_code)]
pub mod feedback;
pub mod login;
pub mod motor;
pub mod notify;
pub mod ops;
pub mod ring;
pub mod sched;
pub mod sound;
pub mod sunrise;
pub mod system;
pub mod upcoming;
pub mod vibrate;
pub mod wake;
