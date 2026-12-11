// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! Powering off, rebooting and sleeping through logind, and asking whether the
//! caller may.

use zbus::proxy::MethodFlags;

use crate::ManagerProxy;

/// What logind can do to the machine
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Action {
    PowerOff,
    Reboot,
    Suspend,
    Hibernate,
    HybridSleep,
}

impl Action {
    pub const ALL: [Action; 5] = [
        Action::PowerOff,
        Action::Reboot,
        Action::Suspend,
        Action::Hibernate,
        Action::HybridSleep,
    ];

    /// The name of its `Manager` method, such as `PowerOff`
    pub const fn name(self) -> &'static str {
        match self {
            Action::PowerOff => "PowerOff",
            Action::Reboot => "Reboot",
            Action::Suspend => "Suspend",
            Action::Hibernate => "Hibernate",
            Action::HybridSleep => "HybridSleep",
        }
    }

    /// Where it is in [`Action::ALL`], for tables indexed by action
    pub const fn index(self) -> usize {
        self as usize
    }
}

/// What logind answers to "may I?"
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Capability {
    Yes,
    /// After authenticating
    Challenge,
    /// Not allowed
    No,
    /// Not possible on this machine
    Na,
}

impl Capability {
    /// What `Can*` answered. An unknown answer is a no, so that a new value in
    /// a later logind does not enable anything.
    pub fn parse(answer: &str) -> Capability {
        match answer {
            "yes" => Capability::Yes,
            "challenge" => Capability::Challenge,
            "na" => Capability::Na,
            _ => Capability::No,
        }
    }

    /// Whether the action can be done, possibly after authenticating
    pub const fn is_allowed(self) -> bool {
        matches!(self, Capability::Yes | Capability::Challenge)
    }
}

/// Asks whether the caller may do an action
pub async fn capability(manager: &ManagerProxy<'_>, action: Action) -> zbus::Result<Capability> {
    let answer = match action {
        Action::PowerOff => manager.can_power_off().await?,
        Action::Reboot => manager.can_reboot().await?,
        Action::Suspend => manager.can_suspend().await?,
        Action::Hibernate => manager.can_hibernate().await?,
        Action::HybridSleep => manager.can_hybrid_sleep().await?,
    };
    Ok(Capability::parse(&answer))
}

/// Does an action, and returns when logind has accepted it.
///
/// With `interactive`, logind may ask the user to authenticate through polkit,
/// and the call waits for as long as that takes. Without it, an action that
/// needs authentication fails.
pub async fn perform(
    manager: &ManagerProxy<'_>,
    action: Action,
    interactive: bool,
) -> zbus::Result<()> {
    // The argument says that polkit may prompt, and the flag that the caller
    // is ready to wait for it
    let flags = if interactive {
        MethodFlags::AllowInteractiveAuth.into()
    } else {
        Default::default()
    };
    manager
        .inner()
        .call_with_flags::<_, _, ()>(action.name(), flags, &(interactive,))
        .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_become_capabilities() {
        assert_eq!(Capability::parse("yes"), Capability::Yes);
        assert_eq!(Capability::parse("challenge"), Capability::Challenge);
        assert_eq!(Capability::parse("no"), Capability::No);
        assert_eq!(Capability::parse("na"), Capability::Na);
        assert_eq!(Capability::parse("something new"), Capability::No);
        assert_eq!(Capability::parse(""), Capability::No);
    }

    #[test]
    fn only_yes_and_challenge_are_allowed() {
        assert!(Capability::Yes.is_allowed());
        assert!(Capability::Challenge.is_allowed());
        assert!(!Capability::No.is_allowed());
        assert!(!Capability::Na.is_allowed());
    }

    #[test]
    fn actions_are_named_after_their_methods_and_indexed_in_order() {
        for (index, action) in Action::ALL.into_iter().enumerate() {
            assert_eq!(action.index(), index);
        }
        let names: Vec<_> = Action::ALL.into_iter().map(Action::name).collect();
        assert_eq!(
            names,
            ["PowerOff", "Reboot", "Suspend", "Hibernate", "HybridSleep"]
        );
    }
}
