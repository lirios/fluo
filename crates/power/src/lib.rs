// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! What this device can do and the state of its power supply, for the shell
//! and the session.
//!
//! Capabilities and actions come from systemd-logind, through `fluo-logind`.
//! The power source, the lid and the batteries come from UPower, and the power
//! profiles from `org.freedesktop.UPower.PowerProfiles`. A daemon that is
//! missing is not an error: it is reported as unavailable, with nothing
//! allowed.
//!
//! [`Service`] follows them on the system bus from a thread of its own, so that
//! a slow or missing daemon never stalls the user interface, and hands what
//! changed to a callback. The callback runs on that thread. A program with an
//! executor of its own can follow just the devices with [`watch_devices`].

mod device;
mod devices;
mod profiles;
mod service;
mod state;

pub use device::{BatteryLevel, Device, DeviceKind, DeviceState, WarningLevel};
pub use devices::{CriticalAction, DISPLAY_DEVICE_PATH, Devices, watch_devices};
pub use fluo_logind::power::Action;
pub use profiles::{PowerProfiles, watch_profiles};
pub use service::{Event, Failure, Service};
pub use state::{Login1, UPower};
