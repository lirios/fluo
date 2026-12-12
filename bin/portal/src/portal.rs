// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! What every interface of the backend shares: names, responses, errors and
//! the option dictionaries xdg-desktop-portal passes.

use std::collections::HashMap;

use zbus::zvariant::{Dict, OwnedValue, Value};

pub(crate) const NAME: &str = "org.freedesktop.impl.portal.desktop.fluo";
pub(crate) const PATH: &str = "/org/freedesktop/portal/desktop";

/// The `response` of a request: it succeeded
pub(crate) const SUCCESS: u32 = 0;
/// The `response` of a request: it ended for any reason but the user
/// cancelling it
pub(crate) const OTHER: u32 = 2;

#[derive(Debug, zbus::DBusError)]
#[zbus(prefix = "org.freedesktop.portal.Error")]
pub(crate) enum Error {
    #[zbus(error)]
    ZBus(zbus::Error),
    Failed(String),
    NotFound(String),
    NotAllowed(String),
}

/// A vardict of options or results
pub(crate) type Options = HashMap<String, OwnedValue>;

/// Typed access to a vardict; a value of the wrong type counts as missing
pub(crate) trait OptionsExt {
    fn value(&self, key: &str) -> Option<&Value<'static>>;

    fn string(&self, key: &str) -> Option<&str> {
        match self.value(key)? {
            Value::Str(text) => Some(text.as_str()),
            _ => None,
        }
    }

    fn strings(&self, key: &str) -> Vec<String> {
        let Some(Value::Array(array)) = self.value(key) else {
            return Vec::new();
        };
        array
            .iter()
            .filter_map(|item| match item {
                Value::Str(text) => Some(text.to_string()),
                _ => None,
            })
            .collect()
    }

    fn boolean(&self, key: &str) -> Option<bool> {
        match self.value(key)? {
            Value::Bool(value) => Some(*value),
            _ => None,
        }
    }
}

impl OptionsExt for Options {
    fn value(&self, key: &str) -> Option<&Value<'static>> {
        // Unwrap a variant inside the variant, which some callers send
        self.get(key).map(|value| match &**value {
            Value::Value(inner) => &**inner,
            value => value,
        })
    }
}

impl OptionsExt for Dict<'static, 'static> {
    fn value(&self, key: &str) -> Option<&Value<'static>> {
        self.iter()
            .find(|(name, _)| matches!(name, Value::Str(name) if name.as_str() == key))
            .map(|(_, value)| match value {
                Value::Value(inner) => &**inner,
                value => value,
            })
    }
}

/// An owned D-Bus value of any basic type
pub(crate) fn owned(value: impl Into<Value<'static>>) -> OwnedValue {
    // Only values carrying file descriptors fail to convert
    OwnedValue::try_from(value.into()).expect("the value holds no file descriptor")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_typed_options() {
        let mut options = Options::new();
        options.insert("name".into(), owned("text"));
        options.insert("list".into(), owned(vec!["a", "b"]));
        options.insert("flag".into(), owned(true));
        options.insert("wrapped".into(), owned(Value::new("inner")));
        assert_eq!(options.string("name"), Some("text"));
        assert_eq!(options.strings("list"), ["a", "b"]);
        assert_eq!(options.boolean("flag"), Some(true));
        assert_eq!(options.string("wrapped"), Some("inner"));
        assert_eq!(options.string("flag"), None);
        assert!(options.strings("missing").is_empty());
    }
}
