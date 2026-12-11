// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! The Association between MIME types and applications specification: which
//! applications open a MIME type, the user's choice first.

use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

use crate::desktop_entry::{self, DesktopEntry};

const DEFAULTS: &str = "Default Applications";
const ADDED: &str = "Added Associations";
const REMOVED: &str = "Removed Associations";
const CACHE: &str = "MIME Cache";

/// The installed applications for `mime_type`, best first, as desktop file
/// IDs without the `.desktop` suffix.
///
/// `desktops` are the lowercase names in `$XDG_CURRENT_DESKTOP`.
/// `config_dirs` and `data_dirs` start with the user's own directory, as
/// [`crate::base_dirs`] gives them.
pub fn handlers(
    mime_type: &str,
    desktops: &[String],
    config_dirs: &[PathBuf],
    data_dirs: &[PathBuf],
) -> Vec<String> {
    let lists = |dir: &Path| -> Vec<PathBuf> {
        desktops
            .iter()
            .map(|desktop| dir.join(format!("{desktop}-mimeapps.list")))
            .chain([dir.join("mimeapps.list")])
            .collect()
    };
    // Every directory, most important first; only data directories hold
    // applications and so a cache
    let mut dirs: Vec<(Vec<PathBuf>, Option<PathBuf>)> =
        config_dirs.iter().map(|dir| (lists(dir), None)).collect();
    dirs.extend(data_dirs.iter().map(|dir| {
        let apps = dir.join("applications");
        (lists(&apps), Some(apps.join("mimeinfo.cache")))
    }));

    let mut defaults = Vec::new();
    let mut associations = Vec::new();
    // Removed associations hide those of the same or less important files
    let mut removed = HashSet::new();
    for (lists, cache) in &dirs {
        for list in lists.iter().filter_map(|path| load(path)) {
            defaults.extend(list.list_in(DEFAULTS, mime_type));
            associations.extend(
                list.list_in(ADDED, mime_type)
                    .into_iter()
                    .filter(|id| !removed.contains(id)),
            );
            removed.extend(list.list_in(REMOVED, mime_type));
        }
        if let Some(cache) = cache.as_deref().and_then(load) {
            associations.extend(
                cache
                    .list_in(CACHE, mime_type)
                    .into_iter()
                    .filter(|id| !removed.contains(id)),
            );
        }
    }

    let mut seen = HashSet::new();
    defaults
        .into_iter()
        .chain(associations)
        .map(|id| id.strip_suffix(".desktop").unwrap_or(&id).to_owned())
        .filter(|id| seen.insert(id.clone()))
        .filter(|id| desktop_entry::find(id, data_dirs).is_some())
        .collect()
}

fn load(path: &Path) -> Option<DesktopEntry> {
    DesktopEntry::load(path).ok()
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    const MAILTO: &str = "x-scheme-handler/mailto";

    struct Dirs {
        _root: tempfile::TempDir,
        config: Vec<PathBuf>,
        data: Vec<PathBuf>,
    }

    impl Dirs {
        fn new() -> Dirs {
            let root = tempfile::tempdir().unwrap();
            let path = |name: &str| root.path().join(name);
            let config = vec![path("config-home"), path("config")];
            let data = vec![path("data-home"), path("data")];
            for dir in &config {
                fs::create_dir_all(dir).unwrap();
            }
            for dir in &data {
                fs::create_dir_all(dir.join("applications")).unwrap();
            }
            Dirs {
                _root: root,
                config,
                data,
            }
        }

        fn install(&self, id: &str) {
            let file = self.data[1].join(format!("applications/{id}.desktop"));
            fs::write(file, "[Desktop Entry]\nType=Application\nExec=app\n").unwrap();
        }

        fn write(&self, path: PathBuf, text: &str) {
            fs::write(path, text).unwrap();
        }

        fn handlers(&self, desktops: &[&str]) -> Vec<String> {
            let desktops: Vec<String> = desktops.iter().map(|d| d.to_string()).collect();
            handlers(MAILTO, &desktops, &self.config, &self.data)
        }
    }

    #[test]
    fn puts_defaults_before_associations_and_the_cache() {
        let dirs = Dirs::new();
        for id in ["cached", "added", "default", "system-default"] {
            dirs.install(id);
        }
        dirs.write(
            dirs.data[1].join("applications/mimeinfo.cache"),
            "[MIME Cache]\nx-scheme-handler/mailto=cached.desktop;added.desktop;\n",
        );
        dirs.write(
            dirs.config[1].join("mimeapps.list"),
            "[Default Applications]\nx-scheme-handler/mailto=system-default.desktop\n",
        );
        dirs.write(
            dirs.config[0].join("mimeapps.list"),
            "[Default Applications]\nx-scheme-handler/mailto=missing.desktop;default.desktop;\n\
             [Added Associations]\nx-scheme-handler/mailto=added.desktop;\n",
        );
        assert_eq!(
            dirs.handlers(&[]),
            ["default", "system-default", "added", "cached"]
        );
    }

    #[test]
    fn desktop_lists_come_first() {
        let dirs = Dirs::new();
        for id in ["generic", "fluo"] {
            dirs.install(id);
        }
        dirs.write(
            dirs.config[0].join("mimeapps.list"),
            "[Default Applications]\nx-scheme-handler/mailto=generic.desktop\n",
        );
        dirs.write(
            dirs.config[0].join("fluo-mimeapps.list"),
            "[Default Applications]\nx-scheme-handler/mailto=fluo.desktop\n",
        );
        assert_eq!(dirs.handlers(&["fluo"]), ["fluo", "generic"]);
        assert_eq!(dirs.handlers(&[]), ["generic"]);
    }

    #[test]
    fn removed_associations_hide_less_important_ones() {
        let dirs = Dirs::new();
        for id in ["cached", "kept"] {
            dirs.install(id);
        }
        dirs.write(
            dirs.data[1].join("applications/mimeinfo.cache"),
            "[MIME Cache]\nx-scheme-handler/mailto=cached.desktop;kept.desktop;\n",
        );
        dirs.write(
            dirs.config[0].join("mimeapps.list"),
            "[Removed Associations]\nx-scheme-handler/mailto=cached.desktop;\n",
        );
        assert_eq!(dirs.handlers(&[]), ["kept"]);
    }

    #[test]
    fn nothing_without_installed_applications() {
        let dirs = Dirs::new();
        dirs.write(
            dirs.config[0].join("mimeapps.list"),
            "[Default Applications]\nx-scheme-handler/mailto=missing.desktop\n",
        );
        assert!(dirs.handlers(&[]).is_empty());
    }
}
