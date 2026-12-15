// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! The wallpapers that Fluo installs, in the XDG data directories.

use std::{
    collections::BTreeMap,
    env,
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
};

const EXTENSIONS: &[&str] = &["jpeg", "jpg", "png", "svg", "webp"];

/// The wallpapers of this system, sorted by file name
pub fn find() -> Vec<PathBuf> {
    find_in(&data_dirs())
}

fn data_dirs() -> Vec<PathBuf> {
    let var = |name| env::var_os(name).filter(|value| !value.is_empty());
    let home = var("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| var("HOME").map(|home| Path::new(&home).join(".local/share")));
    let system =
        var("XDG_DATA_DIRS").unwrap_or_else(|| OsString::from("/usr/local/share:/usr/share"));
    home.into_iter()
        .chain(env::split_paths(&system))
        .filter(|dir| dir.is_absolute())
        .collect()
}

/// The first directory that has a file of a name wins
fn find_in(data_dirs: &[PathBuf]) -> Vec<PathBuf> {
    let mut found = BTreeMap::new();
    for dir in data_dirs {
        let Ok(entries) = fs::read_dir(dir.join("fluo/wallpapers")) else {
            continue;
        };
        for path in entries.filter_map(|entry| entry.ok().map(|entry| entry.path())) {
            let is_image = path
                .extension()
                .and_then(|extension| extension.to_str())
                .is_some_and(|extension| EXTENSIONS.contains(&extension));
            if let (true, Some(name)) = (is_image, path.file_name()) {
                found.entry(name.to_owned()).or_insert(path);
            }
        }
    }
    found.into_values().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn earlier_directories_win() {
        let root = tempfile::tempdir().unwrap();
        let dirs = [root.path().join("home"), root.path().join("system")];
        for dir in &dirs {
            fs::create_dir_all(dir.join("fluo/wallpapers")).unwrap();
            fs::write(dir.join("fluo/wallpapers/a.png"), "").unwrap();
        }
        fs::write(dirs[1].join("fluo/wallpapers/b.jpg"), "").unwrap();
        fs::write(dirs[1].join("fluo/wallpapers/README.md"), "").unwrap();

        assert_eq!(
            find_in(&dirs),
            [
                dirs[0].join("fluo/wallpapers/a.png"),
                dirs[1].join("fluo/wallpapers/b.jpg")
            ]
        );
    }
}
