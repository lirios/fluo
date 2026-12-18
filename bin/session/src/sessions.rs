// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! The sessions the greeter offers: Fluo, and what `wayland-sessions` has.
//!
//! The greeter is QML, which cannot list directories, so it is given the list
//! ready to be handed to greetd.

use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
};

use fluo_xdg::desktop_entry::DesktopEntry;
use serde_json::{Value, json};

use crate::environment::Environment;

/// The session of this Fluo, installed or not
const FLUO: &str = "fluo";

#[derive(Debug, PartialEq)]
pub(crate) struct Session {
    id: String,
    name: String,
    // Each word quoted as needed: greetd hands the line to a shell
    command: Vec<String>,
    // For XDG_CURRENT_DESKTOP
    desktop_names: Vec<String>,
}

impl Session {
    /// What greetd starts the session with, besides its own environment
    fn environment(&self) -> Vec<String> {
        let mut vars = vec![
            "XDG_SESSION_TYPE=wayland".to_owned(),
            format!("XDG_SESSION_DESKTOP={}", self.id),
            format!("DESKTOP_SESSION={}", self.id),
        ];
        if !self.desktop_names.is_empty() {
            vars.push(format!(
                "XDG_CURRENT_DESKTOP={}",
                self.desktop_names.join(":")
            ));
        }
        vars
    }
}

/// The list as the greeter reads it
pub(crate) fn to_json(sessions: &[Session]) -> String {
    let sessions: Vec<Value> = sessions
        .iter()
        .map(|session| {
            json!({
                "id": session.id,
                "name": session.name,
                "command": session.command,
                "environment": session.environment(),
            })
        })
        .collect();
    Value::Array(sessions).to_string()
}

/// Fluo, started with the command line `fluo`, then the other sessions by name
pub(crate) fn list(env: &Environment, fluo: &str, locale: Option<&str>) -> Vec<Session> {
    let mut ours = Session {
        id: FLUO.to_owned(),
        name: "Fluo".to_owned(),
        command: vec![fluo.to_owned()],
        desktop_names: vec!["Fluo".to_owned()],
    };
    let mut others = Vec::new();
    // The first directory with an ID wins, even when that entry is hidden
    let mut seen = HashSet::new();
    for dir in env.data_dirs() {
        for path in entries(&dir.join("wayland-sessions")) {
            let Some(id) = path.file_stem().and_then(|stem| stem.to_str()) else {
                continue;
            };
            if !seen.insert(id.to_owned()) {
                continue;
            }
            let entry = match DesktopEntry::load(&path) {
                Ok(entry) => entry,
                Err(error) => {
                    eprintln!("Could not read {}: {error}", path.display());
                    continue;
                }
            };
            if id == FLUO {
                ours.name = entry.name(locale);
            } else if let Some(session) = session(env, id, &entry, locale) {
                others.push(session);
            }
        }
    }
    others.sort_by_cached_key(|session| (session.name.to_lowercase(), session.id.clone()));
    others.insert(0, ours);
    others
}

fn entries(dir: &Path) -> Vec<PathBuf> {
    let Ok(files) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut paths: Vec<PathBuf> = files
        .flatten()
        .map(|file| file.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "desktop"))
        .collect();
    paths.sort();
    paths
}

/// None for an entry that is not to be offered
fn session(
    env: &Environment,
    id: &str,
    entry: &DesktopEntry,
    locale: Option<&str>,
) -> Option<Session> {
    if entry.boolean("Hidden") || entry.boolean("NoDisplay") {
        return None;
    }
    if let Some(program) = entry
        .string("TryExec")
        .filter(|program| !program.is_empty())
        && env.find_program(&program).is_none()
    {
        return None;
    }
    let command = match entry.command(None, &[], locale) {
        Ok(command) => command,
        Err(error) => {
            eprintln!("Not offering a session: {error}");
            return None;
        }
    };
    Some(Session {
        id: id.to_owned(),
        name: entry.name(locale),
        command: command.iter().map(|word| quote(word)).collect(),
        desktop_names: entry.list("DesktopNames"),
    })
}

fn quote(word: &str) -> String {
    let plain = !word.is_empty()
        && word
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "_-./=:@%+,".contains(c));
    if plain {
        word.to_owned()
    } else {
        format!("'{}'", word.replace('\'', r"'\''"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(root: &Path, dir: &str, id: &str, text: &str) {
        let dir = root.join(dir).join("wayland-sessions");
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join(format!("{id}.desktop")),
            format!("[Desktop Entry]\n{text}"),
        )
        .unwrap();
    }

    fn env(root: &Path) -> Environment {
        let dirs = format!(
            "{}:{}",
            root.join("first").display(),
            root.join("second").display()
        );
        Environment::new(
            [
                ("PATH".into(), "/bin:/usr/bin".into()),
                ("XDG_DATA_DIRS".into(), dirs.into()),
            ],
            false,
        )
    }

    fn ids(sessions: &[Session]) -> Vec<&str> {
        sessions.iter().map(|session| session.id.as_str()).collect()
    }

    #[test]
    fn offers_fluo_without_any_entry() {
        let root = tempfile::tempdir().unwrap();
        let sessions = list(&env(root.path()), "/opt/bin/fluo-session", None);
        assert_eq!(ids(&sessions), ["fluo"]);
        assert_eq!(sessions[0].command, ["/opt/bin/fluo-session"]);
    }

    #[test]
    fn lists_fluo_first_and_the_others_by_name() {
        let root = tempfile::tempdir().unwrap();
        let root = root.path();
        write(
            root,
            "first",
            "gnome",
            "Name=GNOME\nName[it]=Gnomo\nExec=gnome-session \"a b\"\nDesktopNames=GNOME;",
        );
        write(
            root,
            "second",
            "fluo",
            "Name=Fluo desktop\nExec=/usr/bin/fluo-session",
        );
        write(root, "second", "sway", "Name=Sway\nExec=sway");
        // Shadowed by the first directory
        write(root, "second", "gnome", "Name=Old\nExec=old");

        let sessions = list(&env(root), "mine", Some("it_IT.UTF-8"));
        assert_eq!(ids(&sessions), ["fluo", "gnome", "sway"]);
        assert_eq!(sessions[0].name, "Fluo desktop");
        assert_eq!(sessions[0].command, ["mine"]);
        assert_eq!(sessions[1].name, "Gnomo");
        assert_eq!(sessions[1].command, ["gnome-session", "'a b'"]);
        assert_eq!(
            sessions[1].environment(),
            [
                "XDG_SESSION_TYPE=wayland",
                "XDG_SESSION_DESKTOP=gnome",
                "DESKTOP_SESSION=gnome",
                "XDG_CURRENT_DESKTOP=GNOME",
            ]
        );
    }

    #[test]
    fn leaves_out_what_cannot_or_should_not_start() {
        let root = tempfile::tempdir().unwrap();
        let root = root.path();
        write(root, "first", "hidden", "Exec=sh\nHidden=true");
        // Even a hidden entry hides the ones below it
        write(root, "second", "hidden", "Exec=sh");
        write(root, "first", "unlisted", "Exec=sh\nNoDisplay=true");
        write(root, "first", "missing", "Exec=sh\nTryExec=/does/not/exist");
        write(root, "first", "empty", "Name=Empty");
        assert_eq!(ids(&list(&env(root), "mine", None)), ["fluo"]);
    }

    #[test]
    fn quotes_for_the_shell() {
        assert_eq!(quote("/usr/bin/sway"), "/usr/bin/sway");
        assert_eq!(quote("a b"), "'a b'");
        assert_eq!(quote("it's"), r"'it'\''s'");
        assert_eq!(quote("$HOME"), "'$HOME'");
        assert_eq!(quote(""), "''");
    }
}
