// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! The sound devices, application streams and sound cards of the computer, and
//! their settings, for the Sound settings.
//!
//! It is a client of PulseAudio, or of pipewire-pulse, which speaks the same
//! protocol. No sound server is not an error: nothing is available until one
//! answers.
//!
//! [`Service`] follows the server from a thread of its own, so that a slow or
//! missing server never stalls the user interface, and hands what changed to a
//! callback. The callback runs on that thread.

mod apps;
mod client;
mod rows;
mod service;
mod state;

pub use rows::{Change, Role, Row, Value, diff};
pub use service::{Event, Kind, Service};
pub use state::{Card, Device, MAX_VOLUME, Profile, Stream};
