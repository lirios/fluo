// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! The file that describes the screens to simulate. See
//! docs/architecture/outputs.md for its format.

use std::{
    fs, io,
    mem::MaybeUninit,
    os::fd::OwnedFd,
    path::{Path, PathBuf},
};

use rustix::fs::inotify::{self, CreateFlags, ReadFlags, WatchFlags};
use serde::Deserialize;
use smithay::{
    output::Mode,
    utils::{Logical, Point, Transform},
};

use crate::edid::Monitor;

/// Scales and zooms beyond these are mistakes
const SCALES: std::ops::RangeInclusive<f64> = 0.1..=10.0;
/// The largest width or height
const MAX_SIZE: i32 = 16384;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    screens: Vec<Entry>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
struct Entry {
    name: String,
    mode: Option<String>,
    #[serde(default)]
    modes: Vec<String>,
    scale: Option<f64>,
    transform: Option<Turn>,
    position: Option<(i32, i32)>,
    make: Option<String>,
    model: Option<String>,
    serial: Option<String>,
    size_mm: Option<(i32, i32)>,
    edid: Option<PathBuf>,
    zoom: Option<f64>,
}

/// `90` is a number, and `flipped-90` is not
#[derive(Deserialize)]
#[serde(untagged)]
enum Turn {
    Degrees(u32),
    Name(String),
}

/// A screen to simulate.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct FakeScreen {
    pub(super) name: String,
    pub(super) monitor: Monitor,
    /// What the monitor was read from, which tells monitors apart
    edid: Vec<u8>,
    /// The first one is the one to start with
    pub(super) modes: Vec<Mode>,
    pub(super) scale: f64,
    pub(super) transform: Transform,
    pub(super) position: Option<Point<i32, Logical>>,
    /// The size of the window, compared with the screen
    pub(super) zoom: f64,
}

impl FakeScreen {
    /// Whether this is the same monitor on the same connector, which may only
    /// be set up differently.
    pub(super) fn is_same_monitor(&self, other: &FakeScreen) -> bool {
        self.name == other.name && self.monitor == other.monitor && self.edid == other.edid
    }
}

/// Reads `1920x1080@60`, or `1920x1080` for 60 Hz.
fn parse_mode(text: &str) -> Result<Mode, String> {
    let parsed = || {
        let (size, refresh) = text.split_once('@').unwrap_or((text, "60"));
        let (width, height) = size.split_once('x')?;
        let width: i32 = width.trim().parse().ok()?;
        let height: i32 = height.trim().parse().ok()?;
        let refresh: f64 = refresh.trim().parse().ok()?;
        let sides = 1..=MAX_SIZE;
        (sides.contains(&width) && sides.contains(&height) && (1.0..=1000.0).contains(&refresh))
            .then(|| Mode {
                size: (width, height).into(),
                refresh: (refresh * 1000.0).round() as i32,
            })
    };
    parsed().ok_or_else(|| format!("\"{text}\" is not a mode, such as 1920x1080@60"))
}

fn parse_transform(turn: &Turn) -> Result<Transform, String> {
    let name = match turn {
        Turn::Degrees(degrees) => degrees.to_string(),
        Turn::Name(name) => name.clone(),
    };
    Ok(match name.as_str() {
        "normal" | "0" => Transform::Normal,
        "90" => Transform::_90,
        "180" => Transform::_180,
        "270" => Transform::_270,
        "flipped" => Transform::Flipped,
        "flipped-90" => Transform::Flipped90,
        "flipped-180" => Transform::Flipped180,
        "flipped-270" => Transform::Flipped270,
        _ => {
            return Err(format!(
                "\"{name}\" is not a transform: use normal, 90, 180 or 270, or flipped, \
                 flipped-90, flipped-180 or flipped-270"
            ));
        }
    })
}

fn in_range(name: &str, value: Option<f64>) -> Result<f64, String> {
    let value = value.unwrap_or(1.0);
    if SCALES.contains(&value) {
        Ok(value)
    } else {
        Err(format!(
            "the {name} has to be between {} and {}",
            SCALES.start(),
            SCALES.end()
        ))
    }
}

/// `folder` is where paths in the file start.
fn screen(entry: Entry, folder: &Path) -> Result<FakeScreen, String> {
    let (monitor, edid) = if let Some(path) = entry.edid {
        if entry.make.is_some()
            || entry.model.is_some()
            || entry.serial.is_some()
            || entry.size_mm.is_some()
        {
            return Err("edid already gives make, model, serial and size-mm".into());
        }
        let path = folder.join(path);
        let blob = fs::read(&path)
            .map_err(|error| format!("could not read {}: {error}", path.display()))?;
        let monitor =
            Monitor::parse(&blob).ok_or_else(|| format!("{} is not an EDID", path.display()))?;
        (monitor, blob)
    } else {
        let size_mm = entry.size_mm.unwrap_or_default();
        if size_mm.0 < 0 || size_mm.1 < 0 {
            return Err("size-mm cannot be negative".into());
        }
        let monitor = Monitor {
            make: entry.make,
            model: entry.model,
            serial: entry.serial,
            size_mm,
            mode: None,
        };
        (monitor, Vec::new())
    };
    let first = match entry.mode {
        Some(mode) => parse_mode(&mode)?,
        None => monitor
            .mode
            .ok_or("it needs a mode, such as 1920x1080@60")?,
    };
    let mut modes = vec![first];
    for mode in &entry.modes {
        let mode = parse_mode(mode)?;
        if !modes.contains(&mode) {
            modes.push(mode);
        }
    }
    Ok(FakeScreen {
        name: entry.name,
        monitor,
        edid,
        modes,
        scale: in_range("scale", entry.scale)?,
        transform: entry
            .transform
            .as_ref()
            .map_or(Ok(Transform::Normal), parse_transform)?,
        position: entry.position.map(Point::from),
        zoom: in_range("zoom", entry.zoom)?,
    })
}

fn parse(text: &str, folder: &Path) -> Result<Vec<FakeScreen>, String> {
    let file: File = serde_saphyr::from_str(text).map_err(|error| error.to_string())?;
    let mut screens: Vec<FakeScreen> = Vec::new();
    for entry in file.screens {
        let name = entry.name.clone();
        if name.is_empty() {
            return Err("a screen has an empty name".into());
        }
        if screens.iter().any(|screen| screen.name == name) {
            return Err(format!("there are two screens named {name}"));
        }
        screens.push(screen(entry, folder).map_err(|error| format!("{name}: {error}"))?);
    }
    if screens.is_empty() {
        return Err("it has no screens".into());
    }
    Ok(screens)
}

/// Reads the file, with an error that names it.
pub(super) fn load(path: &Path) -> Result<Vec<FakeScreen>, String> {
    let text = fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))?;
    parse(&text, folder_of(path)).map_err(|error| format!("{}: {error}", path.display()))
}

fn folder_of(path: &Path) -> &Path {
    path.parent()
        .filter(|folder| !folder.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
}

/// Follows the file. Editors may replace it, so this watches its folder.
pub(super) fn watch(path: &Path) -> io::Result<OwnedFd> {
    let fd = inotify::init(CreateFlags::CLOEXEC | CreateFlags::NONBLOCK)?;
    inotify::add_watch(
        &fd,
        folder_of(path),
        WatchFlags::CLOSE_WRITE | WatchFlags::MOVED_TO | WatchFlags::ONLYDIR,
    )?;
    Ok(fd)
}

/// Whether the file was among what changed since the last time.
pub(super) fn has_changed(fd: &OwnedFd, path: &Path) -> io::Result<bool> {
    let mut buffer = [MaybeUninit::uninit(); 4096];
    let mut reader = inotify::Reader::new(fd, &mut buffer);
    let mut changed = false;
    loop {
        match reader.next() {
            Ok(event) => {
                let ours = event.file_name().is_some_and(|name| {
                    path.file_name()
                        .is_some_and(|file| file.as_encoded_bytes() == name.to_bytes())
                });
                // When events were lost, the file may have been in them
                changed |= ours || event.events().contains(ReadFlags::QUEUE_OVERFLOW);
            }
            Err(rustix::io::Errno::AGAIN) => return Ok(changed),
            Err(rustix::io::Errno::INTR) => {}
            Err(error) => return Err(error.into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edid::tests::blob;

    fn read(text: &str) -> Result<Vec<FakeScreen>, String> {
        parse(text, Path::new("/nonexistent"))
    }

    #[test]
    fn a_screen_needs_only_a_name_and_a_mode() {
        let screens = read("screens:\n  - name: DP-1\n    mode: 1920x1080\n").unwrap();
        let [screen] = &screens[..] else {
            panic!("{screens:?}")
        };
        assert_eq!(screen.name, "DP-1");
        assert_eq!(screen.monitor, Monitor::default());
        assert_eq!(
            screen.modes,
            [Mode {
                size: (1920, 1080).into(),
                refresh: 60_000
            }]
        );
        assert_eq!((screen.scale, screen.zoom), (1.0, 1.0));
        assert_eq!(screen.transform, Transform::Normal);
        assert_eq!(screen.position, None);
    }

    #[test]
    fn everything_about_a_screen_can_be_set() {
        let screens = read(
            r#"
screens:
  - name: eDP-1
    mode: 1920x1200@59.95
    modes: [1280x800@60, 1920x1200@59.95]
    scale: 1.5
    transform: 90
    position: [-1200, 100]
    make: BOE
    model: NE135
    serial: "0001"
    size-mm: [286, 179]
    zoom: 0.5
  - name: DP-1
    mode: 800x600
    transform: flipped-270
"#,
        )
        .unwrap();
        let screen = &screens[0];
        assert_eq!(screen.modes.len(), 2);
        assert_eq!(screen.modes[0].refresh, 59_950);
        assert_eq!((screen.scale, screen.zoom), (1.5, 0.5));
        assert_eq!(screen.transform, Transform::_90);
        assert_eq!(screen.position, Some((-1200, 100).into()));
        assert_eq!(screen.monitor.make.as_deref(), Some("BOE"));
        assert_eq!(screen.monitor.serial.as_deref(), Some("0001"));
        assert_eq!(screen.monitor.size_mm, (286, 179));
        assert_eq!(screens[1].transform, Transform::Flipped270);
    }

    #[test]
    fn a_dump_gives_the_monitor_and_its_mode() {
        let folder = tempfile::tempdir().unwrap();
        fs::write(folder.path().join("a.bin"), blob("Fluo Test", "FT0001")).unwrap();
        fs::write(folder.path().join("bad.bin"), "nothing").unwrap();
        let path = folder.path().join("screens.yaml");
        let read = |entry: &str| {
            fs::write(&path, format!("screens:\n  - name: DP-1\n{entry}")).unwrap();
            load(&path)
        };
        let screens = read("    edid: a.bin\n").unwrap();
        assert_eq!(screens[0].monitor.model.as_deref(), Some("Fluo Test"));
        assert_eq!(screens[0].modes[0].size, (2560, 1440).into());
        let screens = read("    edid: a.bin\n    mode: 1280x720\n").unwrap();
        assert_eq!(screens[0].modes[0].size, (1280, 720).into());

        let error = read("    edid: bad.bin\n").unwrap_err();
        assert!(error.contains("not an EDID"), "{error}");
        let error = read("    edid: none.bin\n").unwrap_err();
        assert!(error.contains("none.bin"), "{error}");
        let error = read("    edid: a.bin\n    serial: \"2\"\n").unwrap_err();
        assert!(error.contains("already gives"), "{error}");
    }

    #[test]
    fn mistakes_name_the_screen() {
        for (entry, expected) in [
            ("mode: 1920", "1920"),
            ("mode: 0x600", "0x600"),
            ("mode: 800x600@0", "800x600@0"),
            ("scale: 1", "needs a mode"),
            ("mode: 800x600\n    scale: 0", "scale"),
            ("mode: 800x600\n    zoom: -1", "zoom"),
            ("mode: 800x600\n    transform: 45", "45"),
            ("mode: 800x600\n    size-mm: [-1, 2]", "size-mm"),
        ] {
            let error = read(&format!("screens:\n  - name: DP-1\n    {entry}\n")).unwrap_err();
            assert!(error.starts_with("DP-1: "), "{error}");
            assert!(error.contains(expected), "{error}");
        }
    }

    #[test]
    fn mistakes_in_the_file_are_errors() {
        let two = "screens:\n  - {name: A, mode: 8x6}\n  - {name: A, mode: 8x6}\n";
        assert!(read(two).unwrap_err().contains("two screens named A"));
        assert!(read("screens: []\n").unwrap_err().contains("no screens"));
        assert!(read("").is_err());
        let unknown = "screens:\n  - name: A\n    mode: 8x6\n    colour: red\n";
        assert!(read(unknown).unwrap_err().contains("colour"));
        assert!(read("screens:\n  - {name: \"\", mode: 8x6}\n").is_err());
    }

    #[test]
    fn a_monitor_is_told_from_how_it_is_set_up() {
        let read = |entry: &str| {
            let text = format!("screens:\n  - {{name: A, mode: 800x600, {entry}}}\n");
            read(&text).unwrap().remove(0)
        };
        assert!(read("serial: a").is_same_monitor(&read("serial: a, scale: 2")));
        assert!(!read("serial: a").is_same_monitor(&read("serial: b")));
    }

    #[test]
    fn saving_the_file_is_noticed() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("screens.yaml");
        fs::write(&path, "a").unwrap();
        let fd = watch(&path).unwrap();
        assert!(!has_changed(&fd, &path).unwrap());
        fs::write(&path, "b").unwrap();
        assert!(has_changed(&fd, &path).unwrap());
        // As editors do, and other files do not matter
        let other = folder.path().join("screens.yaml~");
        fs::write(&other, "c").unwrap();
        assert!(!has_changed(&fd, &path).unwrap());
        fs::rename(&other, &path).unwrap();
        assert!(has_changed(&fd, &path).unwrap());
    }
}
