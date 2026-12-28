// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! The configuration modules that can be asked for by name.

/// Ids of the modules, as in `qml/ModuleRegistry.qml`, which describes them
pub const MODULES: &[&str] = &[
    "background",
    "dock",
    "locale",
    "displays",
    "sound",
    "keyboard",
    "pointer",
    "power",
    "users",
    "about",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_describes_every_module() {
        let registry = include_str!("../qml/ModuleRegistry.qml");
        let ids: Vec<&str> = registry
            .split("moduleId: \"")
            .skip(1)
            .filter_map(|rest| rest.split('"').next())
            .collect();
        assert_eq!(ids, MODULES);
    }

    #[test]
    fn desktop_file_has_an_action_for_every_module() {
        let entry = include_str!("../../../data/applications/io.liri.Fluo.Settings.desktop.in");
        let actions = entry
            .lines()
            .find_map(|line| line.strip_prefix("Actions="))
            .expect("the entry has actions");
        let actions: Vec<&str> = actions.split_terminator(';').collect();
        assert_eq!(actions, MODULES);
        for id in MODULES {
            assert!(
                entry.contains(&format!("[Desktop Action {id}]")),
                "no group for {id}"
            );
        }
    }
}
