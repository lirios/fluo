// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! What this device can do and the state of its power supply, for the shell.
//!
//! Capabilities and actions come from systemd-logind, through `fluo-logind`.
//! The power source and the lid come from UPower. A daemon that is missing is
//! not an error: it is reported as unavailable, with nothing allowed.
//!
//! [`Service`] follows both daemons on the system bus from a thread of its own,
//! so that a slow or missing daemon never stalls the user interface, and hands
//! what changed to a callback. The callback runs on that thread.

mod service;
mod state;

pub use fluo_logind::power::Action;
pub use service::{Event, Failure, Service};
pub use state::{Login1, UPower};
