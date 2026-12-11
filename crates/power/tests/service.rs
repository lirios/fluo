// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! The service against a mock logind and UPower on a private bus.

#[path = "../../logind/tests/common/mod.rs"]
mod common;

use std::{
    sync::{Arc, Mutex, mpsc},
    time::Duration,
};

use common::Bus;
use fluo_power::{Action, Event, Failure, Login1, Service, UPower};
use zbus::{fdo, interface};

#[derive(Clone, Default)]
struct Logind {
    calls: Arc<Mutex<Vec<(String, bool)>>>,
}

#[interface(name = "org.freedesktop.login1.Manager")]
impl Logind {
    fn can_power_off(&self) -> String {
        "yes".into()
    }

    fn can_reboot(&self) -> String {
        "challenge".into()
    }

    fn can_suspend(&self) -> String {
        "yes".into()
    }

    fn can_hibernate(&self) -> String {
        "na".into()
    }

    fn can_hybrid_sleep(&self) -> String {
        "no".into()
    }

    fn suspend(&self, interactive: bool) {
        self.calls
            .lock()
            .unwrap()
            .push(("Suspend".into(), interactive));
    }

    fn reboot(&self, interactive: bool) -> fdo::Result<()> {
        self.calls
            .lock()
            .unwrap()
            .push(("Reboot".into(), interactive));
        Err(fdo::Error::AccessDenied("Not allowed".into()))
    }
}

struct Upower {
    on_battery: bool,
    lid_is_closed: bool,
}

#[interface(name = "org.freedesktop.UPower")]
impl Upower {
    #[zbus(property)]
    fn on_battery(&self) -> bool {
        self.on_battery
    }

    #[zbus(property)]
    fn lid_is_present(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn lid_is_closed(&self) -> bool {
        self.lid_is_closed
    }
}

fn next(events: &mpsc::Receiver<Event>) -> Event {
    events
        .recv_timeout(Duration::from_secs(10))
        .expect("an event")
}

#[tokio::test]
async fn follows_logind_and_upower_and_does_what_it_is_asked() {
    let dir = tempfile::tempdir().unwrap();
    let Some(bus) = Bus::start(dir.path()) else {
        eprintln!("Skipped: dbus-daemon is not installed");
        return;
    };

    // Only logind is there at first
    let logind = Logind::default();
    let logind_connection = bus.connect().await;
    logind_connection
        .object_server()
        .at("/org/freedesktop/login1", logind.clone())
        .await
        .unwrap();
    logind_connection
        .request_name("org.freedesktop.login1")
        .await
        .unwrap();

    let (sender, events) = mpsc::channel();
    let sender = Mutex::new(sender);
    let service = Service::start_on(bus.connect().await, move |event| {
        sender.lock().unwrap().send(event).is_ok()
    });

    let Event::Login1(login1) = next(&events) else {
        panic!("logind comes first");
    };
    assert!(login1.available);
    assert!(login1.can(Action::PowerOff));
    // Challenge means the user can authenticate
    assert!(login1.can(Action::Reboot));
    assert!(login1.can(Action::Suspend));
    assert!(!login1.can(Action::Hibernate));
    assert!(!login1.can(Action::HybridSleep));
    // UPower is not there, which is the state it started in
    assert!(events.recv_timeout(Duration::from_millis(200)).is_err());

    // UPower comes
    let upower_connection = bus.connect().await;
    upower_connection
        .object_server()
        .at(
            "/org/freedesktop/UPower",
            Upower {
                on_battery: true,
                lid_is_closed: false,
            },
        )
        .await
        .unwrap();
    upower_connection
        .request_name("org.freedesktop.UPower")
        .await
        .unwrap();
    assert_eq!(
        next(&events),
        Event::UPower(UPower {
            available: true,
            on_battery: true,
            lid_present: true,
            lid_closed: false
        })
    );

    // and the lid closes
    let object = upower_connection
        .object_server()
        .interface::<_, Upower>("/org/freedesktop/UPower")
        .await
        .unwrap();
    object.get_mut().await.lid_is_closed = true;
    object
        .get()
        .await
        .lid_is_closed_changed(object.signal_emitter())
        .await
        .unwrap();
    assert_eq!(
        next(&events),
        Event::UPower(UPower {
            available: true,
            on_battery: true,
            lid_present: true,
            lid_closed: true
        })
    );

    // Actions go to logind, with the prompt allowed, and refusals come back
    assert!(service.trigger(Action::Suspend));
    assert!(service.trigger(Action::Reboot));
    assert_eq!(
        next(&events),
        Event::Failed(Failure {
            action: Action::Reboot,
            name: "org.freedesktop.DBus.Error.AccessDenied".into(),
            message: "Not allowed".into()
        })
    );
    let calls = logind.calls.lock().unwrap().clone();
    assert!(calls.contains(&("Suspend".to_owned(), true)));
    assert!(calls.contains(&("Reboot".to_owned(), true)));

    // A daemon that goes away is forgotten
    upower_connection
        .release_name("org.freedesktop.UPower")
        .await
        .unwrap();
    assert_eq!(next(&events), Event::UPower(UPower::default()));
    logind_connection
        .release_name("org.freedesktop.login1")
        .await
        .unwrap();
    assert_eq!(next(&events), Event::Login1(Login1::default()));

    // and nothing is asked of it
    assert!(service.trigger(Action::PowerOff));
    assert_eq!(
        next(&events),
        Event::Failed(Failure {
            action: Action::PowerOff,
            name: "org.freedesktop.DBus.Error.ServiceUnknown".into(),
            message: "systemd-logind is not available".into()
        })
    );

    // It comes back, and refresh asks again
    logind_connection
        .request_name("org.freedesktop.login1")
        .await
        .unwrap();
    let Event::Login1(login1) = next(&events) else {
        panic!("logind came back");
    };
    assert!(login1.available && login1.can(Action::PowerOff));
    assert!(service.refresh());
}

#[tokio::test]
async fn neither_daemon_is_an_error() {
    let dir = tempfile::tempdir().unwrap();
    let Some(bus) = Bus::start(dir.path()) else {
        eprintln!("Skipped: dbus-daemon is not installed");
        return;
    };
    let (sender, events) = mpsc::channel();
    let sender = Mutex::new(sender);
    let service = Service::start_on(bus.connect().await, move |event| {
        sender.lock().unwrap().send(event).is_ok()
    });
    assert!(events.recv_timeout(Duration::from_millis(300)).is_err());
    assert!(service.trigger(Action::Suspend));
    assert!(matches!(
        next(&events),
        Event::Failed(Failure {
            action: Action::Suspend,
            ..
        })
    ));
}
