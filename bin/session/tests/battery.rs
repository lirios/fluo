// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! The session's battery warnings, with a mock UPower and a mock notification
//! server that comes late.

mod common;
#[path = "../../../crates/power/tests/common/mod.rs"]
mod upower;

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::Duration,
};

use common::*;
use upower::{Device, MockUPower};
use zbus::{Connection, interface, object_server::SignalEmitter, zvariant::OwnedValue};

const PATH: &str = "/org/freedesktop/Notifications";
const NAME: &str = "org.freedesktop.Notifications";

#[derive(Clone, Debug, PartialEq)]
enum Call {
    /// The id it replaces, the id it got, the summary and the urgency
    Notify(u32, u32, String, u8),
    Close(u32),
}

#[derive(Clone, Default)]
struct Notifications {
    calls: Arc<Mutex<Vec<Call>>>,
    last_id: Arc<Mutex<u32>>,
}

#[interface(name = "org.freedesktop.Notifications")]
impl Notifications {
    #[allow(clippy::too_many_arguments)]
    fn notify(
        &self,
        _app_name: String,
        replaces_id: u32,
        _app_icon: String,
        summary: String,
        _body: String,
        _actions: Vec<String>,
        hints: HashMap<String, OwnedValue>,
        _expire_timeout: i32,
    ) -> u32 {
        let id = if replaces_id == 0 {
            let mut last = self.last_id.lock().unwrap();
            *last += 1;
            *last
        } else {
            replaces_id
        };
        let urgency = u8::try_from(&hints["urgency"]).unwrap();
        self.calls
            .lock()
            .unwrap()
            .push(Call::Notify(replaces_id, id, summary, urgency));
        id
    }

    fn close_notification(&self, id: u32) {
        self.calls.lock().unwrap().push(Call::Close(id));
    }

    #[zbus(signal)]
    async fn notification_closed(
        emitter: &SignalEmitter<'_>,
        id: u32,
        reason: u32,
    ) -> zbus::Result<()>;
}

/// Waits for `count` calls since the last time, and takes them
async fn calls(server: &Notifications, count: usize) -> Vec<Call> {
    for _ in 0..200 {
        if server.calls.lock().unwrap().len() >= count {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    // And that no more come
    tokio::time::sleep(Duration::from_millis(200)).await;
    std::mem::take(&mut *server.calls.lock().unwrap())
}

/// A notification server with its ids, which starts with the call
async fn serve(fixture: &Fixture, server: &Notifications) -> Connection {
    let connection = fixture.bus.connect().await;
    connection
        .object_server()
        .at(PATH, server.clone())
        .await
        .unwrap();
    connection.request_name(NAME).await.unwrap();
    connection
}

fn notify(replaces: u32, id: u32, summary: &str, urgency: u8) -> Call {
    Call::Notify(replaces, id, summary.to_owned(), urgency)
}

#[tokio::test]
async fn warns_about_batteries_through_whatever_notification_server_there_is() {
    let Some(fixture) = Fixture::new() else {
        return;
    };
    // Low before the session starts, and before there is a server
    let low = Device {
        warning: 3,
        ..Device::battery()
    };
    let upower = MockUPower::start(
        fixture.system.connect().await,
        "Hibernate",
        &[("DisplayDevice", low)],
    )
    .await;
    let observer = fixture.bus.connect().await;
    let mut session = fixture.session(&["--no-systemd"]);
    wait_for_name(&observer, MANAGER).await;
    fixture.env_of("autostart.env").await;

    let server = Notifications::default();
    let connection = serve(&fixture, &server).await;
    assert_eq!(calls(&server, 1).await, [notify(0, 1, "Battery low", 1)]);

    // The next level replaces the notification
    upower
        .change("DisplayDevice", |battery| battery.warning = 4)
        .await;
    assert_eq!(
        calls(&server, 1).await,
        [notify(1, 1, "Battery critically low", 2)]
    );

    // A server that comes back has lost it
    connection.release_name(NAME).await.unwrap();
    connection.request_name(NAME).await.unwrap();
    assert_eq!(
        calls(&server, 1).await,
        [notify(0, 2, "Battery critically low", 2)]
    );

    // unless the user had dismissed it
    let emitter = SignalEmitter::new(&connection, PATH).unwrap();
    Notifications::notification_closed(&emitter, 2, 2)
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
    connection.release_name(NAME).await.unwrap();
    connection.request_name(NAME).await.unwrap();
    assert!(calls(&server, 0).await.is_empty());

    // A new level is still news
    upower
        .change("DisplayDevice", |battery| battery.warning = 5)
        .await;
    assert_eq!(
        calls(&server, 1).await,
        [notify(0, 3, "Battery almost empty", 2)]
    );

    // Charging closes it
    upower
        .change("DisplayDevice", |battery| {
            battery.state = 1;
            battery.warning = 1;
        })
        .await;
    assert_eq!(calls(&server, 1).await, [Call::Close(3)]);

    // A peripheral has its own, which goes with it
    upower
        .add(
            "mouse",
            Device {
                warning: 3,
                ..Device::mouse()
            },
        )
        .await;
    assert_eq!(
        calls(&server, 1).await,
        [notify(0, 4, "MX Mouse battery low", 1)]
    );
    upower.remove("mouse").await;
    assert_eq!(calls(&server, 1).await, [Call::Close(4)]);

    assert!(fixture.logout().await.success());
    session.wait().await.unwrap();
}
