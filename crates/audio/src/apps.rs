// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! The name and the icon of the application that a stream belongs to.

use std::{collections::HashMap, env, path::PathBuf};

use fluo_xdg::{
    base_dirs,
    desktop_entry::{self, DesktopEntry},
};

use crate::state::Props;

/// The properties that may hold the desktop file ID of an application, the
/// most reliable first
const IDS: [&str; 5] = [
    "pipewire.access.portal.app_id",
    "application.id",
    "application.icon_name",
    "application.process.binary",
    "application.name",
];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct App {
    /// Empty when nothing says what the application is called
    pub name: String,
    /// The name of a themed icon, or an absolute path, or empty
    pub icon: String,
}

/// Looks applications up in the desktop entries, which it reads once each
pub(crate) struct Apps {
    data_dirs: Vec<PathBuf>,
    locale: Option<String>,
    /// What the desktop entry of an ID says, if there is one
    entries: HashMap<String, Option<App>>,
}

impl Apps {
    pub fn new(data_dirs: Vec<PathBuf>, locale: Option<String>) -> Apps {
        Apps {
            data_dirs,
            locale,
            entries: HashMap::new(),
        }
    }

    pub fn from_environment() -> Apps {
        let locale = ["LC_ALL", "LC_MESSAGES", "LANG"]
            .iter()
            .find_map(|name| env::var(name).ok().filter(|value| !value.is_empty()));
        Apps::new(base_dirs::data_dirs(), locale)
    }

    /// Takes the properties of the stream and of its client, of which the
    /// stream's win
    pub fn identify(&mut self, client: Option<&Props>, stream: &Props) -> App {
        let get = |key: &str| {
            stream
                .get(key)
                .or_else(|| client.and_then(|client| client.get(key)))
                .filter(|value| !value.is_empty())
                .map(String::as_str)
        };
        let entry = IDS.iter().filter_map(|key| get(key)).find_map(|id| {
            self.entry(id)
                .or_else(|| self.entry(&id.to_ascii_lowercase()))
        });
        let fallback = |keys: &[&str]| {
            keys.iter()
                .find_map(|key| get(key))
                .unwrap_or_default()
                .to_owned()
        };
        let mut app = entry.unwrap_or_default();
        if app.name.is_empty() {
            app.name = fallback(&["application.name", "application.process.binary"]);
        }
        if app.icon.is_empty() {
            app.icon = fallback(&["application.icon_name", "media.icon_name"]);
        }
        app
    }

    fn entry(&mut self, id: &str) -> Option<App> {
        if let Some(known) = self.entries.get(id) {
            return known.clone();
        }
        let app = desktop_entry::find(id, &self.data_dirs)
            .and_then(|path| DesktopEntry::load(&path).ok())
            .map(|entry| App {
                name: entry.name(self.locale.as_deref()),
                icon: entry.string("Icon").unwrap_or_default(),
            });
        self.entries.insert(id.to_owned(), app.clone());
        app
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    fn props(pairs: &[(&str, &str)]) -> Props {
        pairs
            .iter()
            .map(|(key, value)| (key.to_string(), value.to_string()))
            .collect()
    }

    fn entries() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let applications = dir.path().join("applications");
        fs::create_dir(&applications).unwrap();
        fs::write(
            applications.join("org.example.Player.desktop"),
            "[Desktop Entry]\nName=Player\nName[it]=Lettore\nIcon=org.example.Player\n",
        )
        .unwrap();
        fs::write(
            applications.join("browser.desktop"),
            "[Desktop Entry]\nName=Web Browser\n",
        )
        .unwrap();
        dir
    }

    fn apps(dir: &tempfile::TempDir) -> Apps {
        Apps::new(vec![dir.path().to_path_buf()], Some("it_IT.UTF-8".into()))
    }

    #[test]
    fn takes_the_name_and_icon_of_the_desktop_entry() {
        let dir = entries();
        let stream = props(&[
            ("application.id", "org.example.Player"),
            ("application.name", "player-engine"),
            ("application.icon_name", "something-else"),
        ]);
        assert_eq!(
            apps(&dir).identify(None, &stream),
            App {
                name: "Lettore".into(),
                icon: "org.example.Player".into()
            }
        );
    }

    #[test]
    fn finds_the_entry_from_the_client_and_by_the_binary() {
        let dir = entries();
        let client = props(&[("application.process.binary", "Browser")]);
        let stream = props(&[("application.icon_name", "web-browser")]);
        // The entry has no icon, so the stream's is used
        assert_eq!(
            apps(&dir).identify(Some(&client), &stream),
            App {
                name: "Web Browser".into(),
                icon: "web-browser".into()
            }
        );
    }

    #[test]
    fn falls_back_to_what_the_stream_says() {
        let dir = entries();
        let stream = props(&[
            ("application.name", "Test Tone"),
            ("application.process.binary", "tone"),
            ("media.icon_name", "audio-x-generic"),
        ]);
        assert_eq!(
            apps(&dir).identify(None, &stream),
            App {
                name: "Test Tone".into(),
                icon: "audio-x-generic".into()
            }
        );
        assert_eq!(apps(&dir).identify(None, &Props::new()), App::default());
    }
}
