// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! Backlight devices read from a fake sysfs tree.

use std::{fs, os::unix::fs::symlink, path::Path};

use fluo_backlight::{Device, Kind, devices, preferred};

/// A device directory, with its parent device linked as sysfs does
fn add(root: &Path, name: &str, kind: &str, maximum: &str, current: &str, parent: Option<&Path>) {
    let base = root.join("class").join(name);
    fs::create_dir_all(&base).unwrap();
    fs::write(base.join("type"), format!("{kind}\n")).unwrap();
    fs::write(base.join("max_brightness"), format!("{maximum}\n")).unwrap();
    fs::write(base.join("brightness"), format!("{current}\n")).unwrap();
    if let Some(parent) = parent {
        fs::create_dir_all(parent).unwrap();
        symlink(parent, base.join("device")).unwrap();
    }
}

#[test]
fn reads_every_device_by_name() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let connector = root.join("devices/pci0000:00/0000:00:02.0/drm/card1/card1-eDP-1");
    add(
        root,
        "intel_backlight",
        "raw",
        "96000",
        "48000",
        Some(&connector),
    );
    add(root, "acpi_video0", "firmware", "15", "7", None);
    // Unreadable or unknown entries are left out
    add(root, "broken", "raw", "many", "1", None);
    add(root, "strange", "magic", "10", "1", None);

    let class = root.join("class");
    let found = devices(&class);
    assert_eq!(
        found,
        [
            Device {
                name: "acpi_video0".into(),
                kind: Kind::Firmware,
                maximum: 15,
                current: 7,
                parent: None,
            },
            Device {
                name: "intel_backlight".into(),
                kind: Kind::Raw,
                maximum: 96000,
                current: 48000,
                parent: Some("card1-eDP-1".into()),
            },
        ]
    );
    assert_eq!(found[1].normalized(), 0.5);

    // The panel's own device wins over the firmware's
    assert_eq!(preferred(&found, Some("eDP-1")), Some(1));
    assert_eq!(preferred(&found, None), Some(0));

    // The current value changes behind our back, so it is read again
    fs::write(class.join("intel_backlight/brightness"), "9600\n").unwrap();
    assert_eq!(
        Device::read(&class, "intel_backlight").unwrap().current,
        9600
    );
}

#[test]
fn no_backlight_means_no_devices() {
    let dir = tempfile::tempdir().unwrap();
    assert!(devices(&dir.path().join("missing")).is_empty());
    assert!(devices(dir.path()).is_empty());
}
