// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! Following and choosing power profiles, through
//! `org.freedesktop.UPower.PowerProfiles`, which `power-profiles-daemon` and
//! `tuned-ppd` provide.

use std::collections::HashMap;

use futures_util::{Stream, StreamExt, stream};
use zbus::{
    Connection, MatchRule, MessageStream, fdo,
    message::Type,
    zvariant::{OwnedValue, Value},
};

const NAME: &str = "org.freedesktop.UPower.PowerProfiles";
const PATH: &str = "/org/freedesktop/UPower/PowerProfiles";
const PROPERTIES: &str = "org.freedesktop.DBus.Properties";

/// The power profiles of the system
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PowerProfiles {
    /// Whether the service answered
    pub available: bool,
    /// Such as `balanced`
    pub active: String,
    /// What can be chosen, such as `power-saver` and `performance`
    pub profiles: Vec<String>,
    /// Why performance is lower than it should be, such as `lap-detected`, or
    /// empty when it is not
    pub degraded: String,
}

impl PowerProfiles {
    fn from_properties(properties: &HashMap<String, OwnedValue>) -> PowerProfiles {
        let text = |name: &str| {
            properties
                .get(name)
                .and_then(|value| <&str>::try_from(value).ok())
                .unwrap_or_default()
                .to_owned()
        };
        let profiles = properties
            .get("Profiles")
            .and_then(|value| value.try_clone().ok())
            .and_then(|value| Vec::<HashMap<String, OwnedValue>>::try_from(value).ok())
            .unwrap_or_default()
            .iter()
            .filter_map(|profile| {
                <&str>::try_from(profile.get("Profile")?)
                    .ok()
                    .map(str::to_owned)
            })
            .collect();
        PowerProfiles {
            available: true,
            active: text("ActiveProfile"),
            profiles,
            degraded: text("PerformanceDegraded"),
        }
    }
}

/// Asks for a profile to be the active one
pub(crate) async fn set_active(connection: &Connection, profile: &str) -> zbus::Result<()> {
    connection
        .call_method(
            Some(NAME),
            PATH,
            Some(PROPERTIES),
            "Set",
            &(NAME, "ActiveProfile", Value::from(profile)),
        )
        .await?;
    Ok(())
}

async fn read(connection: &Connection) -> PowerProfiles {
    let reply = connection
        .call_method(Some(NAME), PATH, Some(PROPERTIES), "GetAll", &NAME)
        .await;
    match reply.and_then(|reply| reply.body().deserialize::<HashMap<String, OwnedValue>>()) {
        Ok(properties) => PowerProfiles::from_properties(&properties),
        Err(_) => PowerProfiles::default(),
    }
}

/// Follows the power profiles, on an executor of the caller's. The stream
/// gives them now and whenever they change, starting with the first answer:
/// nothing comes while the service is not there.
pub async fn watch_profiles(
    connection: &Connection,
) -> zbus::Result<impl Stream<Item = PowerProfiles> + Send + Unpin + 'static> {
    // Subscribed before reading, so that no change is missed
    let owners = fdo::DBusProxy::new(connection)
        .await?
        .receive_name_owner_changed_with_args(&[(0, NAME)])
        .await?;
    let rule = MatchRule::builder()
        .msg_type(Type::Signal)
        .sender(NAME)?
        .path(PATH)?
        .interface(PROPERTIES)?
        .member("PropertiesChanged")?
        .build();
    let changes = MessageStream::for_match_rule(rule, connection, None).await?;
    // What is new is read from the service; only whether it left matters
    let inputs = stream::select(
        owners.map(|signal| signal.args().is_ok_and(|args| args.new_owner().is_none())),
        changes.map(|_| false),
    )
    .boxed();

    let state = (connection.clone(), inputs, PowerProfiles::default(), false);
    Ok(
        stream::unfold(state, async |(connection, mut inputs, last, started)| {
            let mut now = if started {
                last.clone()
            } else {
                read(&connection).await
            };
            loop {
                if now != last {
                    return Some((now.clone(), (connection, inputs, now, true)));
                }
                now = if inputs.next().await? {
                    PowerProfiles::default()
                } else {
                    read(&connection).await
                };
            }
        })
        .boxed(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn properties_become_the_profiles() {
        let profile = |name: &'static str| {
            HashMap::from([
                ("Profile".to_owned(), Value::from(name)),
                ("Driver".to_owned(), Value::from("tuned")),
            ])
        };
        let owned = |value: Value<'_>| value.try_to_owned().unwrap();
        let properties = HashMap::from([
            ("ActiveProfile".to_owned(), owned(Value::from("balanced"))),
            (
                "Profiles".to_owned(),
                owned(Value::from(vec![
                    profile("power-saver"),
                    profile("balanced"),
                ])),
            ),
            ("PerformanceDegraded".to_owned(), owned(Value::from(""))),
        ]);
        assert_eq!(
            PowerProfiles::from_properties(&properties),
            PowerProfiles {
                available: true,
                active: "balanced".into(),
                profiles: vec!["power-saver".into(), "balanced".into()],
                degraded: String::new(),
            }
        );
    }
}
