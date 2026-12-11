// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! The locale of the session, from the `io.liri.fluo.locale` settings.
//!
//! An empty setting means the system locale, as configured with localed.

use std::sync::Arc;

use settei::{backends::Watch, engine::SettingsEngine, value::Value};
use tokio::sync::mpsc;
use zbus::{Connection, proxy};

use crate::environment::Environment;

const SCHEMA: &str = "io.liri.fluo.locale";

const LANGUAGE_VARIABLES: &[&str] = &["LANG", "LC_MESSAGES"];
const REGION_VARIABLES: &[&str] = &[
    "LC_CTYPE",
    "LC_NUMERIC",
    "LC_TIME",
    "LC_COLLATE",
    "LC_MONETARY",
    "LC_PAPER",
    "LC_NAME",
    "LC_ADDRESS",
    "LC_TELEPHONE",
    "LC_MEASUREMENT",
    "LC_IDENTIFICATION",
];

#[proxy(
    interface = "org.freedesktop.locale1",
    default_service = "org.freedesktop.locale1",
    default_path = "/org/freedesktop/locale1"
)]
trait Locale1 {
    #[zbus(property)]
    fn locale(&self) -> zbus::Result<Vec<String>>;
}

pub(crate) struct Locale {
    settings: Option<SettingsEngine>,
    system: Option<String>,
    _watch: Option<Watch>,
}

impl Locale {
    /// Reads the settings, and reports when they change on `changes`
    pub(crate) async fn load(changes: mpsc::UnboundedSender<()>) -> Self {
        let settings = match SettingsEngine::new(SCHEMA, None) {
            Ok(settings) => Some(settings),
            Err(error) => {
                eprintln!("Keeping the inherited locale, no locale settings: {error}");
                None
            }
        };
        let watch = settings.as_ref().and_then(|settings| {
            let callback = Arc::new(move |_key: &str| {
                let _ = changes.send(());
            });
            settings
                .watch(callback)
                .inspect_err(|error| eprintln!("Could not watch the locale settings: {error}"))
                .ok()
        });
        let system = match &settings {
            Some(_) => system_language().await,
            None => None,
        };
        Self {
            settings,
            system,
            _watch: watch,
        }
    }

    fn setting(&self, key: &str) -> Option<String> {
        match self.settings.as_ref()?.get(key) {
            Ok(Value::String(value)) if !value.is_empty() => Some(value),
            _ => None,
        }
    }

    /// Sets the locale variables; without settings, the environment stays as it is
    pub(crate) fn apply(&self, env: &mut Environment) {
        if self.settings.is_none() {
            return;
        }
        let language = self.setting("language").or_else(|| self.system.clone());
        let region = self.setting("region").or_else(|| self.system.clone());
        for (name, value) in variables(language.as_deref(), region.as_deref()) {
            env.set(name, value);
        }
    }
}

fn variables(language: Option<&str>, region: Option<&str>) -> Vec<(&'static str, String)> {
    let mut vars = Vec::new();
    if let Some(language) = language {
        vars.extend(
            LANGUAGE_VARIABLES
                .iter()
                .map(|name| (*name, language.to_owned())),
        );
        vars.push(("LANGUAGE", without_codeset(language)));
    }
    if let Some(region) = region {
        vars.extend(
            REGION_VARIABLES
                .iter()
                .map(|name| (*name, region.to_owned())),
        );
    }
    vars
}

// LANGUAGE takes locale names without an encoding: sr_RS.UTF-8@latin is sr_RS@latin
fn without_codeset(locale: &str) -> String {
    let Some((name, rest)) = locale.split_once('.') else {
        return locale.to_owned();
    };
    match rest.split_once('@') {
        Some((_, modifier)) => format!("{name}@{modifier}"),
        None => name.to_owned(),
    }
}

/// LANG as localed knows it
async fn system_language() -> Option<String> {
    let lookup = async {
        let connection = Connection::system().await?;
        Locale1Proxy::new(&connection).await?.locale().await
    };
    let locale = lookup
        .await
        .inspect_err(|error| eprintln!("Could not read the system locale: {error}"))
        .ok()?;
    lang_of(&locale)
}

fn lang_of(locale: &[String]) -> Option<String> {
    locale
        .iter()
        .find_map(|entry| entry.strip_prefix("LANG="))
        .filter(|lang| !lang.is_empty())
        .map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn language_and_region_set_their_own_variables() {
        let vars = variables(Some("it_IT.UTF-8"), Some("de_DE.UTF-8"));
        let value = |name: &str| {
            vars.iter()
                .find(|(var, _)| *var == name)
                .map(|(_, value)| value.as_str())
        };
        assert_eq!(value("LANG"), Some("it_IT.UTF-8"));
        assert_eq!(value("LC_MESSAGES"), Some("it_IT.UTF-8"));
        assert_eq!(value("LANGUAGE"), Some("it_IT"));
        assert_eq!(value("LC_TIME"), Some("de_DE.UTF-8"));
        assert_eq!(value("LC_IDENTIFICATION"), Some("de_DE.UTF-8"));
        assert_eq!(vars.len(), 14);
    }

    #[test]
    fn missing_values_leave_variables_alone() {
        assert!(variables(None, None).is_empty());
        assert_eq!(variables(None, Some("C")).len(), REGION_VARIABLES.len());
    }

    #[test]
    fn language_drops_the_codeset() {
        assert_eq!(without_codeset("sr_RS.UTF-8@latin"), "sr_RS@latin");
        assert_eq!(without_codeset("en_US"), "en_US");
        assert_eq!(without_codeset("C.UTF-8"), "C");
    }

    #[test]
    fn reads_lang_from_localed() {
        let locale = vec![
            "LC_TIME=de_DE.UTF-8".to_owned(),
            "LANG=it_IT.UTF-8".to_owned(),
        ];
        assert_eq!(lang_of(&locale).as_deref(), Some("it_IT.UTF-8"));
        assert_eq!(lang_of(&["LANG=".to_owned()]), None);
        assert_eq!(lang_of(&[]), None);
    }
}
