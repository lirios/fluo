// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! The properties of a user, without any D-Bus.

use std::collections::HashMap;

use zbus::zvariant::{OwnedValue, Value};

/// One login session from the history of a user. Times are seconds since the
/// epoch, and 0 when not set, such as for a session that is still open.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LoginEntry {
    pub login_time: i64,
    pub logout_time: i64,
    /// Terminal or display of the session, such as `tty2` or `:0`
    pub kind: String,
}

/// Password and account expiration. Day counts are -1, and times 0, when they
/// are not set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExpirationPolicy {
    pub account_expiration: i64,
    pub last_password_change: i64,
    pub min_days_between_changes: i64,
    pub max_days_between_changes: i64,
    pub days_to_warn: i64,
    pub days_after_expiration_until_lock: i64,
}

impl ExpirationPolicy {
    /// The answer of `GetPasswordExpirationPolicy`
    pub fn from_answer(answer: (i64, i64, i64, i64, i64, i64)) -> ExpirationPolicy {
        let (expiration, last_change, min, max, warn, lock) = answer;
        ExpirationPolicy {
            account_expiration: seconds(expiration),
            last_password_change: seconds(last_change),
            min_days_between_changes: min,
            max_days_between_changes: max,
            days_to_warn: warn,
            days_after_expiration_until_lock: lock,
        }
    }
}

/// AccountsService uses 0 or -1 for times that are not set
fn seconds(value: i64) -> i64 {
    value.max(0)
}

/// What `org.freedesktop.Accounts.User` has
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UserProps {
    pub user_name: String,
    pub real_name: String,
    pub home_directory: String,
    pub shell: String,
    pub email: String,
    pub language: String,
    pub languages: Vec<String>,
    pub session: String,
    pub session_type: String,
    pub x_session: String,
    pub location: String,
    pub login_frequency: i64,
    pub icon_file: String,
    pub saved: bool,
    pub locked: bool,
    pub password_hint: String,
    pub automatic_login: bool,
    pub system_account: bool,
    pub local_account: bool,
    pub uses_homed: bool,
    /// -1 if the daemon did not say, as 0 is root
    pub user_id: i64,
    pub account_type: i32,
    pub password_mode: i32,
    pub login_time: i64,
    /// Oldest session first
    pub login_history: Vec<LoginEntry>,
}

impl Default for UserProps {
    fn default() -> UserProps {
        UserProps {
            user_name: String::new(),
            real_name: String::new(),
            home_directory: String::new(),
            shell: String::new(),
            email: String::new(),
            language: String::new(),
            languages: Vec::new(),
            session: String::new(),
            session_type: String::new(),
            x_session: String::new(),
            location: String::new(),
            login_frequency: 0,
            icon_file: String::new(),
            saved: false,
            locked: false,
            password_hint: String::new(),
            automatic_login: false,
            system_account: false,
            local_account: false,
            uses_homed: false,
            user_id: -1,
            account_type: 0,
            password_mode: 0,
            login_time: 0,
            login_history: Vec::new(),
        }
    }
}

/// The value itself, without the variants around it
fn unwrap<'a, 'v>(value: &'a Value<'v>) -> &'a Value<'v> {
    match value {
        Value::Value(inner) => unwrap(inner),
        other => other,
    }
}

fn string(value: &Value<'_>) -> String {
    match unwrap(value) {
        Value::Str(text) => text.to_string(),
        _ => String::new(),
    }
}

fn boolean(value: &Value<'_>) -> bool {
    matches!(unwrap(value), Value::Bool(true))
}

/// Any integer, as the daemon is not strict about their sizes
fn integer(value: &Value<'_>) -> Option<i64> {
    Some(match unwrap(value) {
        Value::U8(n) => i64::from(*n),
        Value::I16(n) => i64::from(*n),
        Value::U16(n) => i64::from(*n),
        Value::I32(n) => i64::from(*n),
        Value::U32(n) => i64::from(*n),
        Value::I64(n) => *n,
        Value::U64(n) => i64::try_from(*n).ok()?,
        _ => return None,
    })
}

fn strings(value: &Value<'_>) -> Vec<String> {
    match unwrap(value) {
        Value::Array(items) => items.iter().map(string).collect(),
        _ => Vec::new(),
    }
}

/// `a(xxa{sv})`
fn history(value: &Value<'_>) -> Vec<LoginEntry> {
    let Value::Array(items) = unwrap(value) else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| {
            let Value::Structure(entry) = unwrap(item) else {
                return None;
            };
            let [login, logout, details] = entry.fields() else {
                return None;
            };
            let kind = match unwrap(details) {
                Value::Dict(dict) => dict
                    .iter()
                    .find(|(key, _)| string(key) == "type")
                    .map(|(_, value)| string(value))
                    .unwrap_or_default(),
                _ => String::new(),
            };
            Some(LoginEntry {
                login_time: seconds(integer(login)?),
                logout_time: seconds(integer(logout)?),
                kind,
            })
        })
        .collect()
}

impl UserProps {
    /// Reads the answer of `GetAll`
    pub fn from_dbus(properties: &HashMap<String, OwnedValue>) -> UserProps {
        let mut props = UserProps::default();
        for (name, value) in properties {
            let value: &Value<'_> = value;
            match name.as_str() {
                "UserName" => props.user_name = string(value),
                "RealName" => props.real_name = string(value),
                "HomeDirectory" => props.home_directory = string(value),
                "Shell" => props.shell = string(value),
                "Email" => props.email = string(value),
                "Language" => props.language = string(value),
                "Languages" => props.languages = strings(value),
                "Session" => props.session = string(value),
                "SessionType" => props.session_type = string(value),
                "XSession" => props.x_session = string(value),
                "Location" => props.location = string(value),
                "LoginFrequency" => props.login_frequency = integer(value).unwrap_or(0),
                "IconFile" => props.icon_file = string(value),
                "Saved" => props.saved = boolean(value),
                "Locked" => props.locked = boolean(value),
                "PasswordHint" => props.password_hint = string(value),
                "AutomaticLogin" => props.automatic_login = boolean(value),
                "SystemAccount" => props.system_account = boolean(value),
                "LocalAccount" => props.local_account = boolean(value),
                "UsesHomed" => props.uses_homed = boolean(value),
                "Uid" => props.user_id = integer(value).unwrap_or(-1),
                "AccountType" => {
                    props.account_type = integer(value).map_or(0, |n| n as i32);
                }
                "PasswordMode" => {
                    props.password_mode = integer(value).map_or(0, |n| n as i32);
                }
                "LoginTime" => props.login_time = seconds(integer(value).unwrap_or(0)),
                "LoginHistory" => props.login_history = history(value),
                _ => {}
            }
        }
        props
    }

    /// The name to show: the real name, or else the user name
    pub fn display_name(&self) -> &str {
        if self.real_name.is_empty() {
            &self.user_name
        } else {
            &self.real_name
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zbus::zvariant::{Array, Dict, StructureBuilder};

    fn owned(value: impl Into<Value<'static>>) -> OwnedValue {
        OwnedValue::try_from(value.into()).unwrap()
    }

    #[test]
    fn properties_are_read_whatever_the_integer_sizes() {
        let history = {
            let mut details = Dict::new(
                &zbus::zvariant::Signature::Str,
                &zbus::zvariant::Signature::Variant,
            );
            details
                .append(
                    Value::from("type"),
                    Value::Value(Box::new(Value::from("tty2"))),
                )
                .unwrap();
            let entry = StructureBuilder::new()
                .append_field(Value::I64(1000))
                .append_field(Value::I64(0))
                .append_field(Value::Dict(details))
                .build()
                .unwrap();
            let mut items = Array::new(entry.signature());
            items.append(Value::Structure(entry)).unwrap();
            Value::Array(items)
        };
        let properties = HashMap::from([
            ("UserName".to_owned(), owned("alice")),
            ("RealName".to_owned(), owned("")),
            ("Uid".to_owned(), owned(1000_u64)),
            ("AccountType".to_owned(), owned(1_i32)),
            ("LoginFrequency".to_owned(), owned(7_u64)),
            ("Locked".to_owned(), owned(true)),
            (
                "Languages".to_owned(),
                owned(vec!["it_IT.UTF-8".to_owned()]),
            ),
            ("LoginTime".to_owned(), owned(-1_i64)),
            ("LoginHistory".to_owned(), owned(history)),
            ("Unknown".to_owned(), owned(1_u8)),
        ]);
        let props = UserProps::from_dbus(&properties);
        assert_eq!(props.user_name, "alice");
        assert_eq!(props.display_name(), "alice");
        assert_eq!(props.user_id, 1000);
        assert_eq!(props.account_type, 1);
        assert_eq!(props.login_frequency, 7);
        assert!(props.locked && !props.saved);
        assert_eq!(props.languages, ["it_IT.UTF-8"]);
        assert_eq!(props.login_time, 0);
        assert_eq!(
            props.login_history,
            [LoginEntry {
                login_time: 1000,
                logout_time: 0,
                kind: "tty2".into()
            }]
        );
    }

    #[test]
    fn a_user_without_an_id_has_no_id() {
        assert_eq!(UserProps::default().user_id, -1);
        assert_eq!(UserProps::from_dbus(&HashMap::new()), UserProps::default());
    }

    #[test]
    fn the_real_name_is_shown_when_there_is_one() {
        let props = UserProps {
            user_name: "alice".into(),
            real_name: "Alice".into(),
            ..UserProps::default()
        };
        assert_eq!(props.display_name(), "Alice");
    }

    #[test]
    fn times_that_are_not_set_are_zero() {
        let policy = ExpirationPolicy::from_answer((-1, 86400, 1, 90, 7, -1));
        assert_eq!(policy.account_expiration, 0);
        assert_eq!(policy.last_password_change, 86400);
        assert_eq!(policy.max_days_between_changes, 90);
        assert_eq!(policy.days_after_expiration_until_lock, -1);
    }
}
