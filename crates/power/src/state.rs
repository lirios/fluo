// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the daemons last told, without any D-Bus.

use std::collections::HashMap;

use fluo_logind::power::{Action, Capability};
use zbus::zvariant::Value;

/// What systemd-logind allows
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Login1 {
    /// Whether the daemon answered the last query
    pub available: bool,
    can: [bool; Action::ALL.len()],
}

impl Login1 {
    /// Takes the answers to the queries of every action. A query that failed
    /// is a no, and the daemon is available when any query got an answer.
    pub fn from_answers<E>(
        answers: impl IntoIterator<Item = (Action, Result<Capability, E>)>,
    ) -> Login1 {
        let mut state = Login1::default();
        for (action, answer) in answers {
            if let Ok(capability) = answer {
                state.available = true;
                state.can[action.index()] = capability.is_allowed();
            }
        }
        state
    }

    /// Whether the action is allowed, possibly after authenticating
    pub fn can(&self, action: Action) -> bool {
        self.can[action.index()]
    }
}

/// The power state UPower reports
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UPower {
    /// Whether the daemon answered the last query
    pub available: bool,
    pub on_battery: bool,
    pub lid_present: bool,
    pub lid_closed: bool,
}

impl UPower {
    /// Takes properties of `org.freedesktop.UPower`, all or only the ones that
    /// changed. Others, and values of another type, are ignored.
    pub fn apply<'a>(&mut self, properties: impl IntoIterator<Item = (&'a str, &'a Value<'a>)>) {
        for (name, value) in properties {
            let Ok(value) = bool::try_from(value) else {
                continue;
            };
            match name {
                "OnBattery" => self.on_battery = value,
                "LidIsPresent" => self.lid_present = value,
                "LidIsClosed" => self.lid_closed = value,
                _ => {}
            }
        }
    }

    pub fn from_properties(properties: &HashMap<String, zbus::zvariant::OwnedValue>) -> UPower {
        let mut state = UPower {
            available: true,
            ..UPower::default()
        };
        state.apply(
            properties
                .iter()
                .map(|(name, value)| (name.as_str(), &**value)),
        );
        state
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn logind_is_available_when_anything_answered() {
        let none: Login1 =
            Login1::from_answers(Action::ALL.map(|a| (a, Err::<Capability, ()>(()))));
        assert_eq!(none, Login1::default());
        assert!(!none.available);

        let some = Login1::from_answers([
            (Action::PowerOff, Ok::<_, ()>(Capability::Yes)),
            (Action::Reboot, Ok(Capability::Challenge)),
            (Action::Suspend, Ok(Capability::No)),
            (Action::Hibernate, Ok(Capability::Na)),
            (Action::HybridSleep, Err(())),
        ]);
        assert!(some.available);
        assert!(some.can(Action::PowerOff));
        assert!(some.can(Action::Reboot));
        assert!(!some.can(Action::Suspend));
        assert!(!some.can(Action::Hibernate));
        assert!(!some.can(Action::HybridSleep));
    }

    #[test]
    fn upower_properties_are_applied_as_they_come() {
        let mut state = UPower::default();
        let (yes, no) = (Value::from(true), Value::from(false));
        state.apply([
            ("OnBattery", &yes),
            ("LidIsPresent", &yes),
            ("LidIsClosed", &no),
        ]);
        assert_eq!(
            state,
            UPower {
                available: false,
                on_battery: true,
                lid_present: true,
                lid_closed: false
            }
        );

        // A change names only what changed
        state.apply([("LidIsClosed", &yes)]);
        assert!(state.lid_closed && state.on_battery);

        // Other properties and other types are ignored
        let text = Value::from("battery");
        state.apply([
            ("OnBattery", &text),
            ("Version", &yes),
            ("DaemonVersion", &text),
        ]);
        assert!(state.on_battery);
    }
}
