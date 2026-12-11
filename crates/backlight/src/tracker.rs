// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! The devices a long-running client knows about, such as the shell, and what
//! changes between reads.

use std::path::Path;

use crate::Device;

/// What a refresh changed, for the client to announce
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Changes {
    /// The list of device names
    pub devices: bool,
    /// The selected device
    pub device: bool,
    /// Devices whose brightness or maximum changed, by name
    pub brightness: Vec<String>,
}

/// A brightness to write
#[derive(Debug, PartialEq, Eq)]
pub struct Write {
    pub raw: u32,
    /// Whether it differs from what was known, so the change is to be announced
    pub changed: bool,
}

/// The devices read last, and the selected one, which is the preferred one
/// until a client chooses another
#[derive(Default)]
pub struct Tracker {
    devices: Vec<Device>,
    selected: String,
}

impl Tracker {
    /// Reads the devices under `root` again. The selected device is kept while
    /// it exists, and otherwise becomes the preferred one.
    pub fn refresh(&mut self, root: &Path) -> Changes {
        let devices = crate::devices(root);
        let mut changes = Changes {
            devices: !self
                .devices
                .iter()
                .map(|d| &d.name)
                .eq(devices.iter().map(|d| &d.name)),
            ..Changes::default()
        };

        for device in &devices {
            let old = self.device(&device.name);
            if old.is_none_or(|old| old.current != device.current || old.maximum != device.maximum)
            {
                changes.brightness.push(device.name.clone());
            }
        }
        self.devices = devices;

        if !self.devices.iter().any(|d| d.name == self.selected) {
            let preferred = crate::preferred(&self.devices, None)
                .map(|index| self.devices[index].name.clone())
                .unwrap_or_default();
            changes.device = preferred != self.selected;
            self.selected = preferred;
        }
        changes
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.devices.iter().map(|d| d.name.as_str())
    }

    pub fn selected(&self) -> &str {
        &self.selected
    }

    /// Selects a device, even one that is not known, which then has no range.
    /// Returns whether the selection changed.
    pub fn select(&mut self, name: &str) -> bool {
        if self.selected == name {
            return false;
        }
        self.selected = name.to_owned();
        true
    }

    /// The brightness of a device from 0 to 1, 0 if unknown
    pub fn normalized(&self, name: &str) -> f64 {
        self.device(name).map_or(0.0, Device::normalized)
    }

    /// The raw maximum of a device, 0 if unknown
    pub fn maximum(&self, name: &str) -> u32 {
        self.device(name).map_or(0, |d| d.maximum)
    }

    /// Takes a brightness from 0 to 1 for a device. None when the device is
    /// unknown or has no range, so there is nothing to write.
    pub fn set(&mut self, name: &str, value: f64) -> Option<Write> {
        let device = self.devices.iter_mut().find(|d| d.name == name)?;
        if device.maximum == 0 {
            return None;
        }
        let raw = device.raw_for(value);
        let changed = device.current != raw;
        device.current = raw;
        Some(Write { raw, changed })
    }

    fn device(&self, name: &str) -> Option<&Device> {
        self.devices.iter().find(|d| d.name == name)
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    fn add(root: &Path, name: &str, kind: &str, maximum: u32, current: u32) {
        let dir = root.join(name);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("type"), kind).unwrap();
        fs::write(dir.join("max_brightness"), maximum.to_string()).unwrap();
        fs::write(dir.join("brightness"), current.to_string()).unwrap();
    }

    #[test]
    fn the_preferred_device_is_selected() {
        let root = tempfile::tempdir().unwrap();
        add(root.path(), "intel_backlight", "raw\n", 1000, 500);
        add(root.path(), "acpi_video0", "firmware\n", 10, 5);

        let mut tracker = Tracker::default();
        let changes = tracker.refresh(root.path());
        assert!(changes.devices && changes.device);
        assert_eq!(tracker.selected(), "acpi_video0");
        assert_eq!(
            tracker.names().collect::<Vec<_>>(),
            ["acpi_video0", "intel_backlight"]
        );
        assert_eq!(changes.brightness, ["acpi_video0", "intel_backlight"]);
        assert_eq!(tracker.normalized("intel_backlight"), 0.5);
        assert_eq!(tracker.maximum("intel_backlight"), 1000);
    }

    #[test]
    fn a_refresh_only_reports_what_changed() {
        let root = tempfile::tempdir().unwrap();
        add(root.path(), "panel", "raw", 100, 50);
        let mut tracker = Tracker::default();
        tracker.refresh(root.path());

        assert_eq!(tracker.refresh(root.path()), Changes::default());

        add(root.path(), "panel", "raw", 100, 80);
        let changes = tracker.refresh(root.path());
        assert_eq!(
            changes,
            Changes {
                brightness: vec!["panel".into()],
                ..Changes::default()
            }
        );
        assert_eq!(tracker.normalized("panel"), 0.8);
    }

    #[test]
    fn a_device_that_goes_away_is_replaced() {
        let root = tempfile::tempdir().unwrap();
        add(root.path(), "a", "raw", 100, 50);
        add(root.path(), "b", "raw", 100, 50);
        let mut tracker = Tracker::default();
        tracker.refresh(root.path());
        assert!(tracker.select("b"));
        assert!(!tracker.select("b"));
        assert_eq!(tracker.refresh(root.path()), Changes::default());

        fs::remove_dir_all(root.path().join("b")).unwrap();
        let changes = tracker.refresh(root.path());
        assert!(changes.devices && changes.device);
        assert_eq!(tracker.selected(), "a");

        fs::remove_dir_all(root.path().join("a")).unwrap();
        tracker.refresh(root.path());
        assert_eq!(tracker.selected(), "");
    }

    #[test]
    fn writes_stay_in_range_and_are_remembered() {
        let root = tempfile::tempdir().unwrap();
        add(root.path(), "panel", "raw", 100, 50);
        let mut tracker = Tracker::default();
        tracker.refresh(root.path());

        assert_eq!(
            tracker.set("panel", 0.0),
            Some(Write {
                raw: 1,
                changed: true
            })
        );
        assert_eq!(
            tracker.set("panel", 0.0),
            Some(Write {
                raw: 1,
                changed: false
            })
        );
        assert_eq!(
            tracker.set("panel", 3.0),
            Some(Write {
                raw: 100,
                changed: true
            })
        );
        assert_eq!(tracker.normalized("panel"), 1.0);
    }

    #[test]
    fn unknown_devices_and_empty_ranges_are_not_written() {
        let root = tempfile::tempdir().unwrap();
        add(root.path(), "flat", "raw", 0, 0);
        let mut tracker = Tracker::default();
        tracker.refresh(root.path());

        assert_eq!(tracker.set("flat", 0.5), None);
        assert_eq!(tracker.set("missing", 0.5), None);
        assert_eq!(tracker.normalized("missing"), 0.0);
        assert_eq!(tracker.maximum("missing"), 0);
    }

    #[test]
    fn no_backlight_is_not_an_error() {
        let mut tracker = Tracker::default();
        let changes = tracker.refresh(Path::new("/nonexistent/backlight"));
        assert_eq!(changes, Changes::default());
        assert_eq!(tracker.selected(), "");
        assert_eq!(tracker.names().count(), 0);
    }
}
