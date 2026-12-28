// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! The screens of the computer and how they are set up, for the Displays
//! settings.
//!
//! It is a client of `wlr-output-management-unstable-v1`. A compositor without
//! it is not an error: nothing is available then.
//!
//! [`Service`] follows the compositor from a thread of its own and hands what
//! changed to a callback, which runs on that thread. A setup that it applied
//! has to be confirmed, or it goes back to the one before. [`Draft`] is a setup
//! being edited, which [`Service::apply`] takes. See
//! docs/architecture/outputs.md.

mod draft;
pub mod layout;
mod service;

pub use draft::Draft;
pub use service::{CONFIRM_TIME, Event, Service};

/// A resolution in pixels and a refresh rate in millihertz
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mode {
    pub width: i32,
    pub height: i32,
    pub refresh: i32,
}

impl Mode {
    pub fn size(&self) -> (i32, i32) {
        (self.width, self.height)
    }
}

/// How a screen is turned, counterclockwise as in `wl_output`, and with the
/// numbers of its enumeration
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Transform {
    #[default]
    Normal,
    Turned90,
    Turned180,
    Turned270,
    Flipped,
    Flipped90,
    Flipped180,
    Flipped270,
}

impl Transform {
    const ALL: [Transform; 8] = [
        Transform::Normal,
        Transform::Turned90,
        Transform::Turned180,
        Transform::Turned270,
        Transform::Flipped,
        Transform::Flipped90,
        Transform::Flipped180,
        Transform::Flipped270,
    ];

    pub fn from_number(number: i32) -> Option<Transform> {
        Transform::ALL.get(usize::try_from(number).ok()?).copied()
    }

    pub fn number(self) -> i32 {
        self as i32
    }

    /// Whether width and height trade places
    pub fn is_sideways(self) -> bool {
        self.number() % 2 == 1
    }
}

/// How a screen is set up
#[derive(Clone, Debug, PartialEq)]
pub struct Setup {
    pub enabled: bool,
    /// Nothing for a screen that is off and never was on
    pub mode: Option<Mode>,
    /// The top left corner on the desktop, in logical pixels. Nothing when it
    /// is not known, as the compositor does not tell it of a screen that is off.
    pub position: Option<(i32, i32)>,
    pub transform: Transform,
    pub scale: f64,
}

impl Default for Setup {
    fn default() -> Self {
        Self {
            enabled: false,
            mode: None,
            position: None,
            transform: Transform::Normal,
            scale: 1.0,
        }
    }
}

/// A screen that is plugged in
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Screen {
    /// The connector, which no other screen has
    pub name: String,
    pub description: String,
    /// Empty when it is not known, as the model and the serial number
    pub make: String,
    pub model: String,
    pub serial: String,
    pub modes: Vec<Mode>,
    pub preferred: Option<Mode>,
    pub setup: Setup,
}

impl Screen {
    /// Whether it is the panel of a laptop or the like
    pub fn is_built_in(&self) -> bool {
        ["eDP", "LVDS", "DSI"]
            .iter()
            .any(|connector| self.name.starts_with(connector))
    }

    /// Whether it is the same monitor on the same connector
    pub fn is_same(&self, other: &Screen) -> bool {
        self.name == other.name
            && self.make == other.make
            && self.model == other.model
            && self.serial == other.serial
    }

    /// The size on the desktop, or nothing without a mode
    pub fn size(&self) -> (i32, i32) {
        self.setup.mode.map_or((0, 0), |mode| {
            layout::logical_size(mode.size(), self.setup.transform, self.setup.scale)
        })
    }
}

/// Whether these are the same monitors, in the same order
pub(crate) fn are_same(some: &[Screen], others: &[Screen]) -> bool {
    some.len() == others.len()
        && some
            .iter()
            .zip(others)
            .all(|(screen, other)| screen.is_same(other))
}
