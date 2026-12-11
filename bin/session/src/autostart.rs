// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! XDG autostart, for sessions without systemd; with systemd,
//! systemd-xdg-autostart-generator does this.

use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
};

use fluo_xdg::desktop_entry::DesktopEntry;

use crate::{
    environment::{DESKTOP_NAMES, Environment},
    launcher,
    process::Kind,
    session::State,
};

/// Entries in the autostart directories; the first directory with an ID wins
pub(crate) fn entries(config_dirs: &[PathBuf]) -> Vec<DesktopEntry> {
    let mut seen = HashSet::new();
    let mut entries = Vec::new();
    for dir in config_dirs {
        let Ok(files) = fs::read_dir(dir.join("autostart")) else {
            continue;
        };
        let mut paths: Vec<PathBuf> = files
            .flatten()
            .map(|file| file.path())
            .filter(|path| path.extension().is_some_and(|ext| ext == "desktop"))
            .collect();
        paths.sort();
        for path in paths {
            let Some(id) = path.file_name().map(|name| name.to_os_string()) else {
                continue;
            };
            // Even a hidden entry hides the ones below it
            if !seen.insert(id) {
                continue;
            }
            match DesktopEntry::load(&path) {
                Ok(entry) => entries.push(entry),
                Err(error) => eprintln!("Could not read {}: {error}", path.display()),
            }
        }
    }
    entries
}

/// Why an entry is not started, if it isn't
fn skipped(entry: &DesktopEntry, env: &Environment) -> Option<String> {
    if entry
        .string("Type")
        .is_some_and(|kind| kind != "Application")
    {
        return Some("it is not an application".into());
    }
    if entry.boolean("Hidden") {
        return Some("it is hidden".into());
    }
    if entry
        .string("X-GNOME-Autostart-enabled")
        .is_some_and(|enabled| enabled.trim() == "false")
    {
        return Some("it is disabled".into());
    }
    let ours = |list: Vec<String>| {
        list.iter()
            .any(|name| DESKTOP_NAMES.contains(&name.as_str()))
    };
    let only = entry.list("OnlyShowIn");
    if !only.is_empty() && !ours(only) {
        return Some("it is for other desktops".into());
    }
    if ours(entry.list("NotShowIn")) {
        return Some("it is not for Fluo".into());
    }
    if let Some(program) = entry
        .string("TryExec")
        .filter(|program| !program.is_empty())
        && env.find_program(&program).is_none()
    {
        return Some(format!("{program} is not installed"));
    }
    if entry.boolean("Terminal") {
        return Some("terminal applications are not supported yet".into());
    }
    None
}

/// Starts the autostart entries; the session stops them on logout
pub(crate) async fn start(state: &State) {
    let Some(env) = state.ready_env() else {
        return;
    };
    let locale = launcher::locale_of(&env);
    for entry in entries(&env.config_dirs()) {
        let path = entry.path().display().to_string();
        if let Some(reason) = skipped(&entry, &env) {
            println!("Not starting {path}: {reason}");
            continue;
        }
        let id = id_of(entry.path());
        let command = match entry.command(None, &[], locale.as_deref()) {
            Ok(command) => command,
            Err(error) => {
                eprintln!("Not starting {path}: {error}");
                continue;
            }
        };
        let name = entry.name(locale.as_deref());
        if let Err(error) =
            launcher::start(state, &env, &id, &name, &entry, command, Kind::Autostart).await
        {
            eprintln!("Not starting {path}: {error}");
        }
    }
}

fn id_of(path: &Path) -> String {
    path.file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env() -> Environment {
        Environment::new([("PATH".into(), "/bin:/usr/bin".into())], false)
    }

    fn check(text: &str) -> Option<String> {
        skipped(&DesktopEntry::parse(Path::new("/a.desktop"), text), &env())
    }

    #[test]
    fn filters_entries() {
        assert_eq!(check("[Desktop Entry]\nType=Application\nExec=x"), None);
        assert_eq!(
            check("[Desktop Entry]\nExec=x\nOnlyShowIn=GNOME;Fluo;"),
            None
        );
        assert_eq!(check("[Desktop Entry]\nExec=x\nNotShowIn=KDE;"), None);
        assert_eq!(check("[Desktop Entry]\nExec=x\nTryExec=sh"), None);
        for text in [
            "[Desktop Entry]\nType=Link\nURL=https://example.org",
            "[Desktop Entry]\nExec=x\nHidden=true",
            "[Desktop Entry]\nExec=x\nX-GNOME-Autostart-enabled=false",
            "[Desktop Entry]\nExec=x\nOnlyShowIn=GNOME;KDE;",
            "[Desktop Entry]\nExec=x\nNotShowIn=Fluo;",
            "[Desktop Entry]\nExec=x\nTryExec=surely-not-a-program",
            "[Desktop Entry]\nExec=x\nTerminal=true",
        ] {
            assert!(check(text).is_some(), "{text}");
        }
    }

    #[test]
    fn user_entries_override_system_ones() {
        let user = tempfile::tempdir().unwrap();
        let system = tempfile::tempdir().unwrap();
        for dir in [user.path(), system.path()] {
            fs::create_dir_all(dir.join("autostart")).unwrap();
        }
        fs::write(
            user.path().join("autostart/a.desktop"),
            "[Desktop Entry]\nHidden=true",
        )
        .unwrap();
        fs::write(
            system.path().join("autostart/a.desktop"),
            "[Desktop Entry]\nExec=a",
        )
        .unwrap();
        fs::write(
            system.path().join("autostart/b.desktop"),
            "[Desktop Entry]\nExec=b",
        )
        .unwrap();
        fs::write(system.path().join("autostart/c.txt"), "").unwrap();

        let entries = entries(&[user.path().to_path_buf(), system.path().to_path_buf()]);
        let paths: Vec<_> = entries
            .iter()
            .map(|entry| entry.path().to_path_buf())
            .collect();
        assert_eq!(
            paths,
            [
                user.path().join("autostart/a.desktop"),
                system.path().join("autostart/b.desktop")
            ]
        );
        assert!(entries[0].boolean("Hidden"));
    }
}
