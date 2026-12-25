// SPDX-License-Identifier: GPL-3.0-only
//! What runs whether or not the window is open: scheduling, ringing, notifications.
pub mod feedback;
pub mod notify;
pub mod ops;
pub mod ring;
pub mod sched;
pub mod sound;
pub mod sunrise;
pub mod system;
pub mod upcoming;
pub mod wake;
