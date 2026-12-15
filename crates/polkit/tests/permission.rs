// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! The permission against a mock polkit on a private bus.

#[path = "../../logind/tests/common/mod.rs"]
mod common;

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, mpsc},
    time::Duration,
};

use common::Bus;
use fluo_polkit::{Event, Permission};
use zbus::{Connection, interface, object_server::SignalEmitter};
use zbus_polkit::policykit1::{AuthorizationResult, Subject};

const PATH: &str = "/org/freedesktop/PolicyKit1/Authority";

/// What the mock does, and what it was asked
#[derive(Default)]
struct State {
    authorized: bool,
    /// What the user does when asked: log in, or close the prompt
    on_interaction: Interaction,
    /// The action, the flags and the kind of subject of each check
    checks: Vec<(String, u32, String)>,
    subject_pid: Option<u32>,
}

#[derive(Clone, Copy, Default)]
enum Interaction {
    /// No agent can ask
    #[default]
    NoAgent,
    Authenticates,
    Dismisses,
}

#[derive(Clone, Default)]
struct Mock(Arc<Mutex<State>>);

impl Mock {
    fn checks(&self) -> Vec<(String, u32, String)> {
        self.0.lock().unwrap().checks.clone()
    }

    fn wait_for_checks(&self, count: usize) {
        for _ in 0..500 {
            if self.checks().len() >= count {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("{count} checks, not {:?}", self.checks());
    }
}

struct Authority(Mock);

#[interface(name = "org.freedesktop.PolicyKit1.Authority")]
impl Authority {
    fn check_authorization(
        &self,
        subject: Subject,
        action_id: String,
        _details: HashMap<String, String>,
        flags: u32,
        _cancellation_id: String,
    ) -> AuthorizationResult {
        let mut state = (self.0).0.lock().unwrap();
        state
            .checks
            .push((action_id, flags, subject.subject_kind.clone()));
        state.subject_pid = subject
            .subject_details
            .get("pid")
            .and_then(|pid| u32::try_from(pid.clone()).ok());
        let mut details = HashMap::new();
        let mut is_challenge = false;
        if !state.authorized {
            match (flags & 1 != 0, state.on_interaction) {
                (true, Interaction::Authenticates) => state.authorized = true,
                (true, Interaction::Dismisses) => {
                    details.insert("polkit.dismissed".to_owned(), "true".to_owned());
                }
                _ => is_challenge = true,
            }
        }
        AuthorizationResult {
            is_authorized: state.authorized,
            is_challenge,
            details,
        }
    }

    #[zbus(signal)]
    async fn changed(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;
}

struct Events(mpsc::Receiver<Event>);

impl Events {
    /// The next event that `pick` takes, without anything else mattering
    fn until<T>(&self, mut pick: impl FnMut(&Event) -> Option<T>) -> T {
        loop {
            let event = self
                .0
                .recv_timeout(Duration::from_secs(10))
                .expect("an event");
            if let Some(found) = pick(&event) {
                return found;
            }
        }
    }

    fn nothing_more(&self) -> bool {
        self.0.recv_timeout(Duration::from_millis(300)).is_err()
    }
}

fn start(connection: Connection) -> (Permission, Events) {
    let (sender, receiver) = mpsc::channel();
    let sender = Mutex::new(sender);
    let permission = Permission::start_on(connection, move |event| {
        sender.lock().unwrap().send(event).is_ok()
    });
    (permission, Events(receiver))
}

#[tokio::test]
async fn follows_polkit_and_asks_when_told_to() {
    let dir = tempfile::tempdir().unwrap();
    let Some(bus) = Bus::start(dir.path()) else {
        eprintln!("Skipped: dbus-daemon is not installed");
        return;
    };
    let mock = Mock::default();
    let daemon = bus.connect().await;
    daemon
        .object_server()
        .at(PATH, Authority(mock.clone()))
        .await
        .unwrap();
    daemon
        .request_name("org.freedesktop.PolicyKit1")
        .await
        .unwrap();

    let (permission, events) = start(bus.connect().await);
    const ACTION: &str = "org.freedesktop.accounts.user-administration";

    // Following an action reads it without asking the user, as this process
    assert!(permission.set_action(ACTION));
    mock.wait_for_checks(1);
    assert_eq!(mock.checks(), [(ACTION.into(), 0, "unix-process".into())]);
    assert_eq!(mock.0.lock().unwrap().subject_pid, Some(std::process::id()));
    assert!(events.nothing_more());

    // With no agent, the user cannot be asked
    assert!(permission.authorize());
    events.until(|event| matches!(event, Event::Asking(true)).then_some(()));
    events.until(|event| matches!(event, Event::Asking(false)).then_some(()));
    let message = events.until(|event| match event {
        Event::Failed(message) => Some(message.clone()),
        _ => None,
    });
    assert!(message.contains("agent"), "{message}");
    assert_eq!(mock.checks()[1], (ACTION.into(), 1, "unix-process".into()));

    // Closing the prompt is not a failure
    mock.0.lock().unwrap().on_interaction = Interaction::Dismisses;
    assert!(permission.authorize());
    events.until(|event| matches!(event, Event::Asking(false)).then_some(()));
    assert!(events.nothing_more());

    // Authenticating opens the lock, which is not asked for again
    mock.0.lock().unwrap().on_interaction = Interaction::Authenticates;
    assert!(permission.authorize());
    events.until(|event| matches!(event, Event::Authorized(true)).then_some(()));
    let checks = mock.checks().len();
    assert!(permission.authorize());
    assert!(events.nothing_more());
    assert_eq!(mock.checks().len(), checks);

    // It closes when polkit says that the authorization changed
    mock.0.lock().unwrap().authorized = false;
    mock.0.lock().unwrap().on_interaction = Interaction::NoAgent;
    let emitter = SignalEmitter::new(&daemon, PATH).unwrap();
    Authority::changed(&emitter).await.unwrap();
    events.until(|event| matches!(event, Event::Authorized(false)).then_some(()));

    // An action that is authorized already is open at once
    mock.0.lock().unwrap().authorized = true;
    assert!(permission.set_action("org.example.other"));
    events.until(|event| matches!(event, Event::Authorized(true)).then_some(()));
}

#[tokio::test]
async fn missing_polkit_is_a_failure_to_authorize_not_a_crash() {
    let dir = tempfile::tempdir().unwrap();
    let Some(bus) = Bus::start(dir.path()) else {
        eprintln!("Skipped: dbus-daemon is not installed");
        return;
    };
    let (permission, events) = start(bus.connect().await);

    assert!(permission.set_action("org.example.action"));
    assert!(events.nothing_more());
    assert!(permission.authorize());
    events.until(|event| matches!(event, Event::Failed(_)).then_some(()));
}
