// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! The service against a mock AccountsService on a private bus.

#[path = "../../logind/tests/common/mod.rs"]
mod common;

use std::{
    sync::{Arc, Mutex, mpsc},
    time::Duration,
};

use common::Bus;
use fluo_accounts::{Event, Failure, Found, Request, Service, UserCall};
use zbus::{
    Connection, fdo, interface,
    object_server::SignalEmitter,
    zvariant::{ObjectPath, OwnedObjectPath},
};

fn path(uid: u64) -> String {
    format!("/org/freedesktop/Accounts/User{uid}")
}

/// What the mock was asked
#[derive(Clone, Default)]
struct Calls(Arc<Mutex<Vec<String>>>);

impl Calls {
    fn push(&self, call: impl Into<String>) {
        self.0.lock().unwrap().push(call.into());
    }

    fn all(&self) -> Vec<String> {
        self.0.lock().unwrap().clone()
    }

    fn wait_for(&self, call: &str) -> Vec<String> {
        for _ in 0..500 {
            if self.all().iter().any(|c| c.starts_with(call)) {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        self.all()
    }
}

struct Manager {
    users: Vec<u64>,
    calls: Calls,
}

#[interface(name = "org.freedesktop.Accounts")]
impl Manager {
    #[zbus(property)]
    fn daemon_version(&self) -> String {
        "test".into()
    }

    #[zbus(property)]
    fn has_multiple_users(&self) -> bool {
        true
    }

    fn list_cached_users(&self) -> Vec<OwnedObjectPath> {
        self.users
            .iter()
            .map(|uid| ObjectPath::try_from(path(*uid)).unwrap().into())
            .collect()
    }

    fn find_user_by_id(&self, id: i64) -> OwnedObjectPath {
        ObjectPath::try_from(path(id as u64)).unwrap().into()
    }

    fn find_user_by_name(&self, name: String) -> fdo::Result<OwnedObjectPath> {
        let uid = match name.as_str() {
            "bob" => self.users[1],
            _ => return Err(fdo::Error::Failed(format!("No user {name}"))),
        };
        Ok(ObjectPath::try_from(path(uid)).unwrap().into())
    }

    fn get_users_languages(&self) -> Vec<String> {
        vec!["it_IT.UTF-8".into(), "en_US.UTF-8".into()]
    }

    fn uncache_user(&self, name: String) {
        self.calls.push(format!("UncacheUser {name}"));
    }

    #[zbus(signal)]
    async fn user_added(emitter: &SignalEmitter<'_>, user: ObjectPath<'_>) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn user_deleted(emitter: &SignalEmitter<'_>, user: ObjectPath<'_>) -> zbus::Result<()>;
}

struct User {
    uid: u64,
    name: String,
    real_name: String,
    calls: Calls,
}

#[interface(name = "org.freedesktop.Accounts.User")]
impl User {
    #[zbus(property)]
    fn uid(&self) -> u64 {
        self.uid
    }

    #[zbus(property)]
    fn user_name(&self) -> String {
        self.name.clone()
    }

    #[zbus(property)]
    fn real_name(&self) -> String {
        self.real_name.clone()
    }

    #[zbus(property)]
    fn languages(&self) -> Vec<String> {
        vec!["it_IT.UTF-8".into()]
    }

    async fn set_real_name(
        &mut self,
        name: String,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) {
        self.real_name = name;
        let _ = Self::changed(&emitter).await;
    }

    fn set_shell(&self, _shell: String) -> fdo::Result<()> {
        Err(fdo::Error::AccessDenied("Not allowed".into()))
    }

    fn set_password(&self, hash: String, hint: String) {
        self.calls.push(format!("SetPassword {hash} {hint}"));
    }

    fn get_password_expiration_policy(&self) -> (i64, i64, i64, i64, i64, i64) {
        (86400, -1, 1, 90, 7, -1)
    }

    fn set_password_expiration_policy(&self, min: i64, max: i64, warn: i64, lock: i64) {
        self.calls.push(format!(
            "SetPasswordExpirationPolicy {min} {max} {warn} {lock}"
        ));
    }

    fn set_user_expiration_policy(&self, seconds: i64) {
        self.calls
            .push(format!("SetUserExpirationPolicy {seconds}"));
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

async fn add_user(connection: &Connection, calls: &Calls, uid: u64, name: &str, real_name: &str) {
    connection
        .object_server()
        .at(
            path(uid),
            User {
                uid,
                name: name.into(),
                real_name: real_name.into(),
                calls: calls.clone(),
            },
        )
        .await
        .unwrap();
}

#[tokio::test]
async fn follows_accountsservice_and_does_what_it_is_asked() {
    let dir = tempfile::tempdir().unwrap();
    let Some(bus) = Bus::start(dir.path()) else {
        eprintln!("Skipped: dbus-daemon is not installed");
        return;
    };
    let me = u64::from(rustix::process::getuid().as_raw());
    let (alice, bob, carol) = (path(me), path(me + 1), path(me + 2));
    let calls = Calls::default();

    let daemon = bus.connect().await;
    daemon
        .object_server()
        .at(
            "/org/freedesktop/Accounts",
            Manager {
                users: vec![me, me + 1],
                calls: calls.clone(),
            },
        )
        .await
        .unwrap();
    add_user(&daemon, &calls, me, "alice", "Alice").await;
    add_user(&daemon, &calls, me + 1, "bob", "").await;
    daemon
        .request_name("org.freedesktop.Accounts")
        .await
        .unwrap();

    let (sender, receiver) = mpsc::channel();
    let sender = Mutex::new(sender);
    let service = Service::start_on(bus.connect().await, move |event| {
        sender.lock().unwrap().send(event).is_ok()
    });
    let events = Events(receiver);

    // What the daemon has, and who is the current user
    let version = events.until(|event| match event {
        Event::Daemon {
            version,
            has_multiple_users: true,
            ..
        } => Some(version.clone()),
        _ => None,
    });
    assert_eq!(version, "test");
    events.until(|event| matches!(event, Event::Available(true)).then_some(()));
    let props = events.until(|event| match event {
        Event::User { path, props } if *path == alice => Some(props.clone()),
        _ => None,
    });
    assert_eq!(props.user_name, "alice");
    assert_eq!(props.display_name(), "Alice");
    assert_eq!(props.user_id, me as i64);
    assert_eq!(props.languages, ["it_IT.UTF-8"]);
    events.until(|event| matches!(event, Event::Listed(p) if *p == alice).then_some(()));
    events.until(|event| matches!(event, Event::Current(p) if *p == alice).then_some(()));

    // A change of the daemon is followed
    assert!(service.user(
        &alice,
        UserCall::Text("SetRealName", "Alice Liddell".into())
    ));
    let real_name = events.until(|event| match event {
        Event::User { path, props } if *path == alice => Some(props.real_name.clone()),
        _ => None,
    });
    assert_eq!(real_name, "Alice Liddell");

    // The password goes hashed
    assert!(service.user(
        &alice,
        UserCall::Password {
            password: "secret".into(),
            hint: "the hint".into()
        }
    ));
    let sent = calls
        .wait_for("SetPassword")
        .into_iter()
        .find(|call| call.starts_with("SetPassword"))
        .unwrap();
    assert!(
        sent.starts_with("SetPassword $") && sent.ends_with(" the hint"),
        "{sent}"
    );
    assert!(!sent.contains("secret"));
    events.until(|event| matches!(event, Event::PasswordSet(p) if *p == alice).then_some(()));

    // A refusal comes back as it is
    assert!(service.user(&alice, UserCall::Text("SetShell", "/bin/false".into())));
    let failure = events.until(|event| match event {
        Event::Failed(failure) => Some(failure.clone()),
        _ => None,
    });
    assert_eq!(
        failure,
        Failure {
            path: Some(alice.clone()),
            method: "SetShell".into(),
            name: "org.freedesktop.DBus.Error.AccessDenied".into(),
            message: "Not allowed".into()
        }
    );

    // Expiration is read on demand, and written as it is
    assert!(service.user(&alice, UserCall::LoadPolicy));
    let policy = events.until(|event| match event {
        Event::Policy { path, policy } if *path == alice => Some(*policy),
        _ => None,
    });
    assert_eq!(policy.account_expiration, 86400);
    assert_eq!(policy.last_password_change, 0);
    assert_eq!(policy.max_days_between_changes, 90);
    assert!(service.user(&alice, UserCall::PasswordPolicy([1, 90, 7, -1])));
    assert!(service.user(&alice, UserCall::AccountExpiration(-1)));
    let all = calls.wait_for("SetUserExpirationPolicy");
    assert!(
        all.contains(&"SetPasswordExpirationPolicy 1 90 7 -1".to_owned()),
        "{all:?}"
    );
    assert!(
        all.contains(&"SetUserExpirationPolicy -1".to_owned()),
        "{all:?}"
    );

    // The manager's requests
    assert!(service.request(Request::LoadUsersLanguages));
    let languages = events.until(|event| match event {
        Event::UsersLanguages(languages) => Some(languages.clone()),
        _ => None,
    });
    assert_eq!(languages, ["it_IT.UTF-8", "en_US.UTF-8"]);
    assert!(service.request(Request::FindUserByName("bob".into())));
    events.until(|event| {
        matches!(event, Event::Found { path, how: Found::Find } if *path == bob).then_some(())
    });
    assert!(service.request(Request::FindUserByName("nobody".into())));
    let failure = events.until(|event| match event {
        Event::Failed(failure) => Some(failure.clone()),
        _ => None,
    });
    assert_eq!(
        (failure.path, failure.method.as_str()),
        (None, "FindUserByName")
    );
    assert!(service.request(Request::UncacheUser("bob".into())));
    assert!(
        calls
            .wait_for("UncacheUser")
            .contains(&"UncacheUser bob".to_owned())
    );

    // Users come and go
    add_user(&daemon, &calls, me + 2, "carol", "Carol").await;
    let emitter = SignalEmitter::new(&daemon, "/org/freedesktop/Accounts").unwrap();
    Manager::user_added(&emitter, ObjectPath::try_from(carol.as_str()).unwrap())
        .await
        .unwrap();
    events.until(|event| matches!(event, Event::Listed(p) if *p == carol).then_some(()));
    Manager::user_deleted(&emitter, ObjectPath::try_from(carol.as_str()).unwrap())
        .await
        .unwrap();
    events.until(|event| matches!(event, Event::Unlisted(p) if *p == carol).then_some(()));
    events.until(|event| matches!(event, Event::Forgotten(p) if *p == carol).then_some(()));
    // The current user is never forgotten
    Manager::user_deleted(&emitter, ObjectPath::try_from(alice.as_str()).unwrap())
        .await
        .unwrap();
    events.until(|event| matches!(event, Event::Unlisted(p) if *p == alice).then_some(()));
    assert!(events.nothing_more());

    // The daemon goes away, and comes back
    daemon
        .release_name("org.freedesktop.Accounts")
        .await
        .unwrap();
    events.until(|event| matches!(event, Event::Available(false)).then_some(()));
    daemon
        .request_name("org.freedesktop.Accounts")
        .await
        .unwrap();
    events.until(|event| matches!(event, Event::Available(true)).then_some(()));
    events.until(|event| matches!(event, Event::Listed(p) if *p == alice).then_some(()));
}

#[tokio::test]
async fn a_missing_daemon_is_not_an_error() {
    let dir = tempfile::tempdir().unwrap();
    let Some(bus) = Bus::start(dir.path()) else {
        eprintln!("Skipped: dbus-daemon is not installed");
        return;
    };
    let (sender, receiver) = mpsc::channel();
    let sender = Mutex::new(sender);
    let service = Service::start_on(bus.connect().await, move |event| {
        sender.lock().unwrap().send(event).is_ok()
    });
    let events = Events(receiver);
    // It is never available, and what could not be read is said
    let failure = events.until(|event| match event {
        Event::Failed(failure) => Some(failure.clone()),
        _ => None,
    });
    assert_eq!(failure.path, None);
    assert!(service.request(Request::LoadUsersLanguages));
    events.until(|event| {
        matches!(event, Event::Failed(f) if f.method == "GetUsersLanguages").then_some(())
    });
}
