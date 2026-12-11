// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! Backlight devices and their brightness, for the compositor and the shell.
//!
//! Devices are the entries of `/sys/class/backlight`. The kernel does not
//! notify changes made by others, so read a device again before acting on it.
//! Writing a brightness is up to `fluo-logind`, so that no special permissions
//! are needed.

use std::{fs, io, path::Path};

pub mod tracker;

/// Where the kernel lists backlight devices
pub const SYSFS_BACKLIGHT: &str = "/sys/class/backlight";

/// How much one step changes the brightness, in percent of the maximum
const STEP_PERCENT: f64 = 5.0;

/// How a device controls the backlight, from the most to the least preferred
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    /// Through the firmware, such as ACPI
    Firmware,
    /// Through a platform driver
    Platform,
    /// Through the registers of the graphics card
    Raw,
}

impl Kind {
    fn parse(text: &str) -> Option<Kind> {
        match text.trim() {
            "firmware" => Some(Kind::Firmware),
            "platform" => Some(Kind::Platform),
            "raw" => Some(Kind::Raw),
            _ => None,
        }
    }
}

/// A step of the brightness keys
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Up,
    Down,
}

/// A backlight device, as read from sysfs
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Device {
    /// Its name in `/sys/class/backlight`, which logind also takes
    pub name: String,
    pub kind: Kind,
    pub maximum: u32,
    pub current: u32,
    /// The device it belongs to, such as the DRM connector `card1-eDP-1`
    pub parent: Option<String>,
}

impl Device {
    /// Reads a device from a directory laid out like `/sys/class/backlight`
    pub fn read(root: &Path, name: &str) -> io::Result<Device> {
        let base = root.join(name);
        let kind = Kind::parse(&fs::read_to_string(base.join("type"))?)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "unknown backlight type"))?;
        let parent = fs::canonicalize(base.join("device"))
            .ok()
            .and_then(|path| Some(path.file_name()?.to_string_lossy().into_owned()));
        Ok(Device {
            name: name.to_owned(),
            kind,
            maximum: read_number(&base.join("max_brightness"))?,
            current: read_number(&base.join("brightness"))?,
            parent,
        })
    }

    /// The brightness from 0 to 1
    pub fn normalized(&self) -> f64 {
        if self.maximum == 0 {
            return 0.0;
        }
        f64::from(self.current) / f64::from(self.maximum)
    }

    /// The raw brightness for a value from 0 to 1. It is never 0, because
    /// that turns some panels off completely.
    pub fn raw_for(&self, value: f64) -> u32 {
        self.clamp((value * f64::from(self.maximum)).round())
    }

    /// The raw brightness one step up or down from the current one
    pub fn step(&self, step: Step) -> u32 {
        let delta = (f64::from(self.maximum) * STEP_PERCENT / 100.0)
            .round()
            .max(1.0);
        let current = f64::from(self.current);
        self.clamp(match step {
            Step::Up => current + delta,
            Step::Down => current - delta,
        })
    }

    fn clamp(&self, raw: f64) -> u32 {
        if self.maximum == 0 {
            return 0;
        }
        // NaN becomes 0 and is then raised to 1
        (raw.clamp(0.0, f64::from(self.maximum)) as u32).max(1)
    }

    /// Whether it belongs to a DRM connector, such as `eDP-1`, of any card
    fn belongs_to(&self, connector: &str) -> bool {
        self.parent.as_deref().is_some_and(|parent| {
            parent
                .strip_prefix("card")
                .and_then(|rest| rest.split_once('-'))
                .is_some_and(|(card, name)| {
                    !card.is_empty()
                        && card.bytes().all(|b| b.is_ascii_digit())
                        && name == connector
                })
        })
    }
}

fn read_number(path: &Path) -> io::Result<u32> {
    fs::read_to_string(path)?
        .trim()
        .parse()
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
}

/// Every readable device under `root`, usually [`SYSFS_BACKLIGHT`], by name
pub fn devices(root: &Path) -> Vec<Device> {
    let Ok(entries) = fs::read_dir(root) else {
        return Vec::new();
    };
    let mut devices: Vec<_> = entries
        .filter_map(Result::ok)
        .filter_map(|entry| Device::read(root, &entry.file_name().to_string_lossy()).ok())
        .collect();
    devices.sort_by(|a, b| a.name.cmp(&b.name));
    devices
}

/// The device to use for a screen: the one of its DRM connector, such as
/// `eDP-1`, then by kind as systemd orders them, then by name
pub fn preferred(devices: &[Device], connector: Option<&str>) -> Option<usize> {
    if let Some(connector) = connector
        && let Some(index) = devices
            .iter()
            .position(|device| device.belongs_to(connector))
    {
        return Some(index);
    }
    devices
        .iter()
        .enumerate()
        .min_by(|(_, a), (_, b)| a.kind.cmp(&b.kind).then_with(|| a.name.cmp(&b.name)))
        .map(|(index, _)| index)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn device(name: &str, kind: Kind, parent: Option<&str>) -> Device {
        Device {
            name: name.into(),
            kind,
            maximum: 100,
            current: 50,
            parent: parent.map(Into::into),
        }
    }

    #[test]
    fn kinds_have_sysfs_names() {
        assert_eq!(Kind::parse("firmware\n"), Some(Kind::Firmware));
        assert_eq!(Kind::parse("platform"), Some(Kind::Platform));
        assert_eq!(Kind::parse("raw"), Some(Kind::Raw));
        assert_eq!(Kind::parse("other"), None);
    }

    #[test]
    fn prefers_the_connector_then_the_kind_then_the_name() {
        let devices = [
            device("acpi_video0", Kind::Firmware, Some("LNXVIDEO:00")),
            device("intel_backlight", Kind::Raw, Some("card1-eDP-1")),
            device("acpi_video1", Kind::Firmware, None),
            device("dell_backlight", Kind::Platform, None),
        ];
        assert_eq!(preferred(&devices, Some("eDP-1")), Some(1));
        assert_eq!(preferred(&devices, Some("HDMI-A-1")), Some(0));
        assert_eq!(preferred(&devices, None), Some(0));
        assert_eq!(preferred(&devices[1..], None), Some(1));
        assert_eq!(preferred(&devices[3..], None), Some(0));
        assert_eq!(preferred(&[], Some("eDP-1")), None);
    }

    #[test]
    fn connectors_match_whole_names() {
        let device = device("intel_backlight", Kind::Raw, Some("card1-eDP-1"));
        assert!(device.belongs_to("eDP-1"));
        assert!(!device.belongs_to("eDP-10"));
        assert!(!device.belongs_to("DP-1"));
        let other = Device {
            parent: Some("cardX-eDP-1".into()),
            ..device
        };
        assert!(!other.belongs_to("eDP-1"));
    }

    #[test]
    fn raw_values_never_turn_the_panel_off() {
        let device = device("panel", Kind::Raw, None);
        assert_eq!(device.raw_for(0.0), 1);
        assert_eq!(device.raw_for(0.004), 1);
        assert_eq!(device.raw_for(0.5), 50);
        assert_eq!(device.raw_for(1.0), 100);
        assert_eq!(device.raw_for(7.0), 100);
        assert_eq!(device.raw_for(f64::NAN), 1);
        assert_eq!(device.normalized(), 0.5);
    }

    #[test]
    fn steps_are_five_percent_and_stay_in_range() {
        let mut device = device("panel", Kind::Raw, None);
        assert_eq!(device.step(Step::Up), 55);
        assert_eq!(device.step(Step::Down), 45);
        device.current = 98;
        assert_eq!(device.step(Step::Up), 100);
        device.current = 3;
        assert_eq!(device.step(Step::Down), 1);

        // Small ranges still move by one
        device.maximum = 7;
        device.current = 3;
        assert_eq!(device.step(Step::Up), 4);
        assert_eq!(device.step(Step::Down), 2);
    }

    #[test]
    fn a_device_without_range_stays_at_zero() {
        let mut device = device("panel", Kind::Raw, None);
        device.maximum = 0;
        device.current = 0;
        assert_eq!(device.normalized(), 0.0);
        assert_eq!(device.raw_for(0.5), 0);
        assert_eq!(device.step(Step::Up), 0);
    }
}
