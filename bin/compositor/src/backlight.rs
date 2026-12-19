// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! The backlight of the screen: the brightness keys, and dimming it before it
//! blanks. What was dimmed is restored when this goes.
//!
//! logind writes the brightness and does not answer, so what sysfs says may
//! lag behind what was asked for.

use std::path::PathBuf;

use fluo_backlight::{Device, Step, devices, preferred};

/// Writes the raw brightness of a device
pub(crate) type Write = Box<dyn Fn(&str, u32) -> Result<(), String>>;

/// A device that was dimmed
struct Dimmed {
    name: String,
    before: u32,
    after: u32,
    /// Asked to go back to `before`
    restored: bool,
}

pub(crate) struct Backlight {
    /// Where the devices are, usually `/sys/class/backlight`
    root: PathBuf,
    /// The device of the screen being driven
    device: Option<String>,
    write: Option<Write>,
    dimmed: Option<Dimmed>,
}

impl Backlight {
    /// Without `write`, nothing changes the brightness
    pub(crate) fn new(root: impl Into<PathBuf>, write: Option<Write>) -> Backlight {
        Backlight {
            root: root.into(),
            device: None,
            write,
            dimmed: None,
        }
    }

    /// Picks the device of the screen on `connector`
    pub(crate) fn choose(&mut self, connector: Option<&str>) {
        let devices = devices(&self.root);
        self.device = preferred(&devices, connector).map(|index| devices[index].name.clone());
    }

    /// Someone else may have changed it since it was read last
    fn read(&self, name: &str) -> Option<Device> {
        Device::read(&self.root, name)
            .inspect_err(|error| eprintln!("Could not read the backlight {name}: {error}"))
            .ok()
    }

    fn write(&self, name: &str, raw: u32) {
        if let Some(write) = &self.write
            && let Err(error) = write(name, raw)
        {
            eprintln!("Could not set the backlight {name}: {error}");
        }
    }

    /// A brightness key. Returns the brightness asked for, in percent of the
    /// maximum, or nothing without a backlight.
    pub(crate) fn step(&mut self, step: Step) -> Option<u32> {
        let mut device = self.device.as_deref().and_then(|name| self.read(name))?;
        // The brightness is the user's from now on. Restoring it may not have
        // reached sysfs yet.
        if let Some(dimmed) = self.dimmed.take()
            && dimmed.restored
            && dimmed.name == device.name
            && dimmed.after == device.current
        {
            device.current = dimmed.before;
        }
        device.current = device.step(step);
        self.write(&device.name, device.current);
        Some((device.normalized() * 100.0).round() as u32)
    }

    /// Lowers the brightness to `percent` of the maximum, unless it is as low
    /// already
    pub(crate) fn dim(&mut self, percent: u32) {
        // Dimmed already, with something to go back to
        if self.dimmed.as_ref().is_some_and(|dimmed| !dimmed.restored) {
            return;
        }
        let Some(mut device) = self.device.as_deref().and_then(|name| self.read(name)) else {
            return;
        };
        if let Some(dimmed) = &self.dimmed
            && dimmed.name == device.name
            && dimmed.after == device.current
        {
            device.current = dimmed.before;
        }
        let after = device.raw_for(f64::from(percent) / 100.0);
        if after >= device.current {
            return;
        }
        self.write(&device.name, after);
        self.dimmed = Some(Dimmed {
            name: device.name,
            before: device.current,
            after,
            restored: false,
        });
    }

    /// Undoes [`Backlight::dim`], unless someone else changed the brightness
    /// since. Asking again is fine, and tries again if it did not happen.
    pub(crate) fn restore(&mut self) {
        let Some(dimmed) = &self.dimmed else {
            return;
        };
        let Some(device) = self.read(&dimmed.name) else {
            return;
        };
        // Dimming may not have reached sysfs yet, which shows `before` still
        let ours =
            device.current == dimmed.after || (!dimmed.restored && device.current == dimmed.before);
        if !ours {
            self.dimmed = None;
            return;
        }
        self.write(&dimmed.name, dimmed.before);
        if let Some(dimmed) = &mut self.dimmed {
            dimmed.restored = true;
        }
    }
}

impl Drop for Backlight {
    fn drop(&mut self) {
        self.restore();
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, fs, path::Path, rc::Rc};

    use super::*;

    /// What was asked to be written
    type Writes = Rc<RefCell<Vec<u32>>>;

    fn set(root: &Path, raw: u32) {
        fs::write(root.join("panel/brightness"), format!("{raw}\n")).unwrap();
    }

    fn current(root: &Path) -> u32 {
        Device::read(root, "panel").unwrap().current
    }

    /// A panel with a brightness of `raw` out of 200. With `lagging`, writes do
    /// not reach it.
    fn panel(raw: u32, lagging: bool) -> (tempfile::TempDir, Backlight, Writes) {
        let dir = tempfile::tempdir().unwrap();
        let panel = dir.path().join("panel");
        fs::create_dir(&panel).unwrap();
        fs::write(panel.join("type"), "raw\n").unwrap();
        fs::write(panel.join("max_brightness"), "200\n").unwrap();
        set(dir.path(), raw);
        let writes = Writes::default();
        let (root, record) = (dir.path().to_owned(), writes.clone());
        let write: Write = Box::new(move |name, raw| {
            assert_eq!(name, "panel");
            record.borrow_mut().push(raw);
            if !lagging {
                set(&root, raw);
            }
            Ok(())
        });
        let mut backlight = Backlight::new(dir.path(), Some(write));
        backlight.choose(None);
        (dir, backlight, writes)
    }

    #[test]
    fn dimming_is_undone() {
        let (dir, mut backlight, writes) = panel(160, false);
        backlight.dim(30);
        assert_eq!(current(dir.path()), 60);
        backlight.dim(30);
        backlight.restore();
        assert_eq!(current(dir.path()), 160);
        backlight.restore();
        backlight.restore();
        assert_eq!(*writes.borrow(), [60, 160]);
    }

    #[test]
    fn a_darker_screen_is_left_alone() {
        for raw in [20, 60] {
            let (_dir, mut backlight, writes) = panel(raw, false);
            backlight.dim(30);
            backlight.restore();
            assert!(writes.borrow().is_empty());
        }
    }

    #[test]
    fn a_brightness_changed_by_someone_else_stays() {
        let (dir, mut backlight, writes) = panel(160, false);
        backlight.dim(30);
        set(dir.path(), 100);
        backlight.restore();
        assert_eq!(current(dir.path()), 100);
        assert_eq!(*writes.borrow(), [60]);
    }

    #[test]
    fn restoring_does_not_wait_for_sysfs() {
        // Input right after dimming
        let (_dir, mut backlight, writes) = panel(160, true);
        backlight.dim(30);
        backlight.restore();
        assert_eq!(*writes.borrow(), [60, 160]);
    }

    #[test]
    fn a_key_after_restoring_steps_from_the_restored_brightness() {
        let (dir, mut backlight, writes) = panel(160, false);
        backlight.dim(30);
        // The restore is on its way
        backlight.restore();
        set(dir.path(), 60);
        backlight.step(Step::Down);
        assert_eq!(writes.borrow().last(), Some(&150));
        backlight.restore();
        assert_eq!(current(dir.path()), 150);
    }

    #[test]
    fn a_key_says_what_it_asked_for() {
        // Whether or not sysfs shows it yet
        let (_dir, mut backlight, writes) = panel(160, true);
        assert_eq!(backlight.step(Step::Up), Some(85));
        assert_eq!(*writes.borrow(), [170]);
    }

    #[test]
    fn going_away_restores() {
        let (dir, mut backlight, _writes) = panel(160, false);
        backlight.dim(30);
        drop(backlight);
        assert_eq!(current(dir.path()), 160);
    }

    #[test]
    fn without_a_backlight_nothing_happens() {
        let dir = tempfile::tempdir().unwrap();
        let mut backlight = Backlight::new(dir.path(), Some(Box::new(|_, _| panic!())));
        backlight.choose(Some("eDP-1"));
        backlight.dim(30);
        assert_eq!(backlight.step(Step::Up), None);
        backlight.restore();
    }
}
