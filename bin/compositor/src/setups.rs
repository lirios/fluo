// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! How the screens were set up, for each set of monitors that was plugged in
//! together. See docs/architecture/outputs.md.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error};
use smithay::{output::Mode, utils::Transform};

use crate::outputs::{
    SCALES, Screen, ScreenState, Screens, Turn, format_mode, parse_mode, parse_transform,
};

/// How many setups are remembered. The oldest are forgotten.
const MAX_SETUPS: usize = 100;

const HEADER: &str = "# Written by fluo-compositor when the screens are set up\n";

/// A monitor, and how it was set up.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
struct Entry {
    connector: String,
    make: String,
    model: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    serial: Option<String>,
    enabled: bool,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        serialize_with = "write_mode",
        deserialize_with = "read_mode"
    )]
    mode: Option<Mode>,
    /// Nothing to have it placed next to the others
    #[serde(default, skip_serializing_if = "Option::is_none")]
    position: Option<(i32, i32)>,
    #[serde(
        serialize_with = "write_transform",
        deserialize_with = "read_transform"
    )]
    transform: Transform,
    #[serde(deserialize_with = "read_scale")]
    scale: f64,
}

fn write_mode<S: Serializer>(mode: &Option<Mode>, serializer: S) -> Result<S::Ok, S::Error> {
    mode.map(format_mode).serialize(serializer)
}

/// One that makes no sense is not worth losing the rest for: the monitor gets
/// the mode it prefers.
fn read_mode<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<Mode>, D::Error> {
    let text = Option::<String>::deserialize(deserializer)?;
    Ok(text.and_then(|text| {
        parse_mode(&text)
            .inspect_err(|error| eprintln!("Ignoring the mode of a remembered screen: {error}"))
            .ok()
    }))
}

fn write_transform<S: Serializer>(transform: &Transform, serializer: S) -> Result<S::Ok, S::Error> {
    Turn::from(*transform).serialize(serializer)
}

fn read_transform<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Transform, D::Error> {
    parse_transform(&Turn::deserialize(deserializer)?).map_err(D::Error::custom)
}

fn read_scale<'de, D: Deserializer<'de>>(deserializer: D) -> Result<f64, D::Error> {
    let scale = f64::deserialize(deserializer)?;
    if SCALES.contains(&scale) {
        Ok(scale)
    } else {
        Err(D::Error::custom(format!("{scale} is not a usable scale")))
    }
}

impl Entry {
    fn of(screen: &Screen) -> Self {
        let physical = screen.output.physical_properties();
        let state = ScreenState::of(screen);
        Self {
            connector: state.name,
            make: physical.make,
            model: physical.model,
            serial: screen.serial.clone(),
            enabled: state.enabled,
            mode: state.mode,
            position: state.position.map(|position| (position.x, position.y)),
            transform: state.transform,
            scale: state.scale,
        }
    }

    /// The setup for the screen that is named `name` now
    fn state(&self, name: String) -> ScreenState {
        ScreenState {
            name,
            enabled: self.enabled,
            mode: self.mode,
            position: self.position.map(Into::into),
            transform: self.transform,
            scale: self.scale,
        }
    }

    fn is_same_model(&self, other: &Entry) -> bool {
        self.make == other.make && self.model == other.model && self.serial == other.serial
    }
}

/// The screens that were plugged in together
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
struct Setup {
    screens: Vec<Entry>,
}

impl Setup {
    /// Which of its monitors each of `plugged` is. One goes by its connector,
    /// or else by its serial number: docks do not always name connectors the
    /// same, and cables get swapped.
    fn find(&self, plugged: &[Entry]) -> Vec<Option<&Entry>> {
        let mut left: Vec<_> = self.screens.iter().collect();
        let mut found = vec![None; plugged.len()];
        for by_connector in [true, false] {
            for (screen, found) in plugged.iter().zip(&mut found) {
                if found.is_some() {
                    continue;
                }
                let index = left.iter().position(|entry| {
                    entry.is_same_model(screen)
                        && if by_connector {
                            entry.connector == screen.connector
                        } else {
                            entry.serial.is_some()
                        }
                });
                *found = index.map(|index| left.remove(index));
            }
        }
        found
    }

    /// Its monitors in the order of `plugged`, if they are the same ones.
    fn find_all(&self, plugged: &[Entry]) -> Option<Vec<&Entry>> {
        if self.screens.len() != plugged.len() {
            return None;
        }
        self.find(plugged).into_iter().collect()
    }
}

#[derive(Default, Deserialize, Serialize)]
struct File {
    setups: Vec<Setup>,
}

/// The setups to go back to.
#[derive(Debug, Default)]
pub(crate) struct Setups {
    /// One for each set of monitors, the most recent first
    list: Vec<Setup>,
    /// Where they are kept, or nothing to forget them at the end
    file: Option<PathBuf>,
}

impl Setups {
    /// The setups in a file, which does not need to be there yet.
    pub(crate) fn load(file: PathBuf) -> Self {
        let list = read(&file).unwrap_or_else(|error| {
            eprintln!(
                "Could not read how the screens were set up from {}: {error}",
                file.display()
            );
            Vec::new()
        });
        Self {
            list,
            file: Some(file),
        }
    }

    /// Remembers how the screens are set up, for when the same are plugged in.
    pub(crate) fn remember(&mut self, screens: &Screens) {
        let setup = Setup {
            screens: screens.iter().map(Entry::of).collect(),
        };
        if setup.screens.is_empty() || self.list.first() == Some(&setup) {
            return;
        }
        self.list
            .retain(|other| other.find_all(&setup.screens).is_none());
        self.list.insert(0, setup);
        self.list.truncate(MAX_SETUPS);
        if let Some(file) = &self.file
            && let Err(error) = write(file, &self.list)
        {
            eprintln!(
                "Could not save how the screens are set up to {}: {error}",
                file.display()
            );
        }
    }

    /// How to set up the screens now that some came or went, of which
    /// `plugged_in` are the new ones: as they were the last time that the same
    /// monitors were there. If they never were, the ones that stayed are left
    /// as they are, and the new ones get what depends on the monitor and not
    /// on the others: the mode, scale and transform they had last.
    pub(crate) fn recall(&self, screens: &Screens, plugged_in: &[String]) -> Vec<ScreenState> {
        let plugged: Vec<_> = screens.iter().map(Entry::of).collect();
        if let Some(found) = self.list.iter().find_map(|setup| setup.find_all(&plugged)) {
            return found
                .into_iter()
                .zip(plugged)
                .map(|(entry, screen)| entry.state(screen.connector))
                .collect();
        }
        plugged
            .into_iter()
            .filter(|screen| plugged_in.contains(&screen.connector))
            .filter_map(|screen| {
                let screen = [screen];
                let last = self.list.iter().find_map(|setup| setup.find(&screen)[0])?;
                let [screen] = screen;
                Some(
                    Entry {
                        enabled: screen.enabled,
                        position: screen.position,
                        ..last.clone()
                    }
                    .state(screen.connector),
                )
            })
            .collect()
    }

    /// Forgets every setup. Only for those that are not in a file.
    pub(crate) fn forget(&mut self) {
        self.list.clear();
    }
}

fn read(file: &Path) -> Result<Vec<Setup>, String> {
    let text = match fs::read_to_string(file) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error.to_string()),
    };
    let file: File = serde_saphyr::from_str(&text).map_err(|error| error.to_string())?;
    Ok(file.setups)
}

/// Replaces the file at once, so that it is never there by half.
fn write(file: &Path, setups: &[Setup]) -> Result<(), String> {
    let text = serde_saphyr::to_string(&File {
        setups: setups.to_vec(),
    })
    .map_err(|error| error.to_string())?;
    let new = file.with_extension("yaml.new");
    let folder = file.parent().unwrap_or(Path::new("."));
    fs::create_dir_all(folder)
        .and_then(|()| fs::write(&new, format!("{HEADER}{text}")))
        .and_then(|()| fs::rename(&new, file))
        .map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use smithay::output::Output;

    use super::*;
    use crate::{edid::Monitor, outputs::output_scale};

    fn screen(connector: &str, model: &str, serial: Option<&str>) -> Screen {
        let monitor = Monitor {
            make: Some("Liri".into()),
            model: Some(model.into()),
            serial: serial.map(Into::into),
            ..Default::default()
        };
        let output: Output = monitor.output(connector.into());
        let mode = Mode {
            size: (2560, 1440).into(),
            refresh: 59_951,
        };
        output.change_current_state(Some(mode), None, None, None);
        Screen::new(output, monitor.serial)
    }

    fn panel() -> Screen {
        screen("eDP-1", "Panel", None)
    }

    fn scaled(screen: Screen, scale: f64) -> Screen {
        let output = &screen.output;
        output.change_current_state(None, None, Some(output_scale(scale)), None);
        screen
    }

    fn plugged(list: impl IntoIterator<Item = Screen>) -> Screens {
        let mut screens = Screens::default();
        for (index, screen) in list.into_iter().enumerate() {
            screens.insert(index, screen);
        }
        screens
    }

    /// The scales to go back to, by connector
    fn scales(setups: &Setups, screens: &Screens, plugged_in: &[&str]) -> Vec<(String, f64)> {
        let plugged_in: Vec<_> = plugged_in.iter().map(|name| name.to_string()).collect();
        setups
            .recall(screens, &plugged_in)
            .into_iter()
            .map(|state| (state.name, state.scale))
            .collect()
    }

    fn named(scales: &[(&str, f64)]) -> Vec<(String, f64)> {
        scales
            .iter()
            .map(|(name, scale)| (name.to_string(), *scale))
            .collect()
    }

    #[test]
    fn everything_about_a_setup_is_in_the_file() {
        let folder = tempfile::tempdir().unwrap();
        // The folder is made when it is needed
        let file = folder.path().join("fluo/screens.yaml");
        let mut setups = Setups::load(file.clone());
        assert_eq!(setups.list, []);

        let mut off = screen("DP-1", "Desk: #1", Some("0001"));
        off.enabled = false;
        off.position = Some((-2560, 100).into());
        let transforms = [
            Transform::Normal,
            Transform::_90,
            Transform::_180,
            Transform::_270,
            Transform::Flipped,
            Transform::Flipped90,
            Transform::Flipped180,
            Transform::Flipped270,
        ];
        for transform in transforms {
            let turned = scaled(panel(), 1.5);
            let output = &turned.output;
            output.change_current_state(None, Some(transform), None, None);
            let mut other = screen("DP-1", "Desk: #1", Some("0001"));
            other.enabled = off.enabled;
            other.position = off.position;
            let screens = plugged([turned, other]);
            setups.remember(&screens);
            let loaded = Setups::load(file.clone());
            assert_eq!(loaded.list, setups.list);
            assert_eq!(loaded.recall(&screens, &[]), screens.states());
        }
        let left = fs::read_dir(folder.path().join("fluo")).unwrap().count();
        assert_eq!(left, 1);
    }

    #[test]
    fn a_file_that_cannot_be_used_is_no_setup() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("screens.yaml");
        let entry = |scale: &str, mode: &str| {
            format!(
                "setups:\n  - screens:\n      - {{connector: eDP-1, make: Liri, model: Panel, \
                 enabled: true, mode: {mode}, transform: 90, scale: {scale}}}\n"
            )
        };
        for text in ["", "setups: 1", &entry("0", "800x600")] {
            fs::write(&file, text).unwrap();
            assert_eq!(Setups::load(file.clone()).list, [], "{text}");
        }
        fs::write(&file, entry("2", "800x600")).unwrap();
        let state = &Setups::load(file.clone()).recall(&plugged([panel()]), &[])[0];
        assert_eq!((state.scale, state.transform), (2.0, Transform::_90));
        assert_eq!(state.mode.unwrap().size, (800, 600).into());
        // The rest is still good
        fs::write(&file, entry("2", "large")).unwrap();
        let state = &Setups::load(file).recall(&plugged([panel()]), &[])[0];
        assert_eq!((state.scale, state.mode), (2.0, None));
    }

    #[test]
    fn the_last_setup_of_the_same_monitors_counts() {
        let mut setups = Setups::default();
        let desk = || screen("DP-1", "Desk", Some("1"));
        setups.remember(&plugged([scaled(panel(), 2.0)]));
        setups.remember(&plugged([panel(), scaled(desk(), 1.5)]));
        // In any order
        setups.remember(&plugged([scaled(desk(), 3.0), panel()]));
        assert_eq!(setups.list.len(), 2);
        assert_eq!(
            scales(&setups, &plugged([panel(), desk()]), &[]),
            named(&[("eDP-1", 1.0), ("DP-1", 3.0)])
        );
        assert_eq!(
            scales(&setups, &plugged([panel()]), &[]),
            named(&[("eDP-1", 2.0)])
        );
    }

    #[test]
    fn a_monitor_with_a_serial_number_is_known_on_any_connector() {
        let mut setups = Setups::default();
        let left = |connector| screen(connector, "Desk", Some("1"));
        let right = |connector| screen(connector, "Desk", Some("2"));
        setups.remember(&plugged([
            scaled(left("DP-1"), 1.5),
            scaled(right("DP-2"), 2.0),
        ]));
        // The cables were swapped
        assert_eq!(
            scales(&setups, &plugged([right("DP-1"), left("DP-2")]), &[]),
            named(&[("DP-1", 2.0), ("DP-2", 1.5)])
        );
        assert_eq!(
            scales(&setups, &plugged([left("DP-5"), right("DP-6")]), &[]),
            named(&[("DP-5", 1.5), ("DP-6", 2.0)])
        );
    }

    #[test]
    fn monitors_that_look_the_same_go_by_their_connector() {
        for serial in [None, Some("same")] {
            let mut setups = Setups::default();
            let monitor = |connector| screen(connector, "Desk", serial);
            setups.remember(&plugged([
                scaled(monitor("DP-1"), 1.5),
                scaled(monitor("DP-2"), 2.0),
            ]));
            assert_eq!(
                scales(&setups, &plugged([monitor("DP-2"), monitor("DP-1")]), &[]),
                named(&[("DP-2", 2.0), ("DP-1", 1.5)])
            );
        }
        let mut setups = Setups::default();
        setups.remember(&plugged([scaled(screen("DP-1", "Desk", None), 1.5)]));
        let moved = plugged([screen("DP-2", "Desk", None)]);
        assert_eq!(scales(&setups, &moved, &["DP-2"]), []);
    }

    #[test]
    fn a_monitor_keeps_its_scale_next_to_others() {
        let mut setups = Setups::default();
        let mut off = scaled(panel(), 1.5);
        off.enabled = false;
        off.position = Some((500, 500).into());
        setups.remember(&plugged([off, screen("DP-1", "Desk", Some("1"))]));

        let screens = plugged([panel(), screen("HDMI-A-1", "Projector", None)]);
        // Only a new one changes
        assert_eq!(scales(&setups, &screens, &["HDMI-A-1"]), []);
        let states = setups.recall(&screens, &["eDP-1".into(), "HDMI-A-1".into()]);
        let [state] = &states[..] else {
            panic!("{states:?}")
        };
        assert_eq!((&*state.name, state.scale), ("eDP-1", 1.5));
        // Which ones are on and where depends on the others
        assert_eq!((state.enabled, state.position), (true, None));
    }

    #[test]
    fn the_oldest_setups_are_forgotten() {
        let mut setups = Setups::default();
        let monitor = |serial: usize| screen("DP-1", "Desk", Some(&serial.to_string()));
        for serial in 0..=MAX_SETUPS {
            setups.remember(&plugged([monitor(serial)]));
        }
        assert_eq!(setups.list.len(), MAX_SETUPS);
        assert_eq!(setups.recall(&plugged([monitor(0)]), &[]), []);
        assert_eq!(setups.recall(&plugged([monitor(1)]), &[]).len(), 1);
        setups.remember(&plugged([]));
        assert_eq!(setups.list.len(), MAX_SETUPS);
    }
}
