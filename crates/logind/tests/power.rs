// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! Power actions and their capabilities, against a mock logind on a private bus.

mod common;

use std::sync::{Arc, Mutex};

use common::Bus;
use fluo_logind::{
    ManagerProxy,
    power::{Action, Capability, capability, perform},
};
use zbus::{fdo, interface, message::Flags};

/// What it was asked, and whether the caller said it could wait for polkit
#[derive(Clone, Default)]
struct Manager {
    calls: Arc<Mutex<Vec<(String, bool, bool)>>>,
}

impl Manager {
    fn record(&self, name: &str, interactive: bool, header: &zbus::message::Header<'_>) {
        let waits = header
            .primary()
            .flags()
            .contains(Flags::AllowInteractiveAuth);
        self.calls
            .lock()
            .unwrap()
            .push((name.to_owned(), interactive, waits));
    }
}

#[interface(name = "org.freedesktop.login1.Manager")]
impl Manager {
    fn can_power_off(&self) -> String {
        "yes".into()
    }

    fn can_reboot(&self) -> String {
        "challenge".into()
    }

    fn can_suspend(&self) -> String {
        "no".into()
    }

    fn can_hibernate(&self) -> String {
        "na".into()
    }

    fn can_hybrid_sleep(&self) -> String {
        "an answer from the future".into()
    }

    fn suspend(&self, interactive: bool, #[zbus(header)] header: zbus::message::Header<'_>) {
        self.record("Suspend", interactive, &header);
    }

    fn reboot(
        &self,
        interactive: bool,
        #[zbus(header)] header: zbus::message::Header<'_>,
    ) -> fdo::Result<()> {
        self.record("Reboot", interactive, &header);
        Err(fdo::Error::AccessDenied("Not allowed".into()))
    }
}

#[tokio::test]
async fn asks_what_the_caller_may_do() {
    let dir = tempfile::tempdir().unwrap();
    let Some(bus) = Bus::start(dir.path()) else {
        eprintln!("Skipped: dbus-daemon is not installed");
        return;
    };
    let logind = Manager::default();
    let service = bus.connect().await;
    service
        .object_server()
        .at("/org/freedesktop/login1", logind.clone())
        .await
        .unwrap();
    service
        .request_name("org.freedesktop.login1")
        .await
        .unwrap();

    let client = bus.connect().await;
    let manager = ManagerProxy::new(&client).await.unwrap();

    let mut answers = Vec::new();
    for action in Action::ALL {
        answers.push(capability(&manager, action).await.unwrap());
    }
    assert_eq!(
        answers,
        [
            Capability::Yes,
            Capability::Challenge,
            Capability::No,
            Capability::Na,
            Capability::No
        ]
    );

    // Challenge means the user can authenticate, so it counts as allowed
    let allowed: Vec<_> = answers.iter().map(|c| c.is_allowed()).collect();
    assert_eq!(allowed, [true, true, false, false, false]);

    perform(&manager, Action::Suspend, false).await.unwrap();
    perform(&manager, Action::Suspend, true).await.unwrap();
    assert_eq!(
        *logind.calls.lock().unwrap(),
        [
            ("Suspend".to_owned(), false, false),
            ("Suspend".to_owned(), true, true)
        ]
    );

    // A refusal comes back as it is
    let error = perform(&manager, Action::Reboot, true).await.unwrap_err();
    assert!(matches!(
        error,
        zbus::Error::MethodError(ref name, _, _)
            if name.as_str() == "org.freedesktop.DBus.Error.AccessDenied"
    ));
}

#[tokio::test]
async fn a_missing_logind_is_an_error_not_a_hang() {
    let dir = tempfile::tempdir().unwrap();
    let Some(bus) = Bus::start(dir.path()) else {
        eprintln!("Skipped: dbus-daemon is not installed");
        return;
    };
    let client = bus.connect().await;
    let manager = ManagerProxy::new(&client).await.unwrap();
    assert!(capability(&manager, Action::PowerOff).await.is_err());
    assert!(perform(&manager, Action::PowerOff, false).await.is_err());
}
