// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! The service against mock fluo-session and logind on a private bus, which
//! stands in for both the session bus and the system bus.

#[path = "../../logind/tests/common/mod.rs"]
mod common;

use std::{
    fs,
    io::Write,
    sync::{Arc, Mutex, mpsc},
    time::Duration,
};

use common::Bus;
use fluo_session_client::{Blocker, Event, Service};
use zbus::{
    Connection, fdo, interface,
    object_server::SignalEmitter,
    zvariant::{ObjectPath, OwnedFd, OwnedObjectPath},
};

const LOGIND: &str = "/org/freedesktop/login1";
const SESSION: &str = "/org/freedesktop/login1/session/_31";

/// What the mocks were asked, and the write ends of the inhibitors handed out
#[derive(Clone, Default)]
struct Calls {
    calls: Arc<Mutex<Vec<String>>>,
    writers: Arc<Mutex<Vec<fs::File>>>,
}

impl Calls {
    fn push(&self, call: impl Into<String>) {
        self.calls.lock().unwrap().push(call.into());
    }

    fn all(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
    }

    /// Whether the last inhibitor is still held: writing fails once no one
    /// holds the read end
    fn holding(&self) -> bool {
        self.writers
            .lock()
            .unwrap()
            .last_mut()
            .is_some_and(|writer| writer.write_all(b"x").is_ok())
    }
}

struct Manager(Calls);

#[interface(name = "org.freedesktop.login1.Manager")]
impl Manager {
    fn get_session(&self, id: String) -> fdo::Result<OwnedObjectPath> {
        if id != "1" {
            return Err(fdo::Error::Failed("No such session".into()));
        }
        Ok(ObjectPath::try_from(SESSION).unwrap().into())
    }

    fn inhibit(&self, what: String, _who: String, _why: String, mode: String) -> OwnedFd {
        self.0.push(format!("Inhibit {what} {mode}"));
        let (reader, writer) = std::io::pipe().unwrap();
        self.0
            .writers
            .lock()
            .unwrap()
            .push(fs::File::from(std::os::fd::OwnedFd::from(writer)));
        std::os::fd::OwnedFd::from(reader).into()
    }

    fn list_inhibitors(&self) -> Vec<(String, String, String, String, u32, u32)> {
        let lock = ["sleep", "Player", "Playing", "block-weak"].map(String::from);
        let [what, who, why, mode] = lock;
        vec![(what, who, why, mode, 1000, 1)]
    }
}

struct Session(Calls);

#[interface(name = "org.freedesktop.login1.Session")]
impl Session {
    fn set_locked_hint(&self, locked: bool) {
        self.0.push(format!("SetLockedHint {locked}"));
    }
}

struct SessionManager(Calls);

#[interface(name = "io.liri.Fluo.SessionManager")]
impl SessionManager {
    fn logout(&self) {
        self.0.push("Logout");
    }

    fn force_logout(&self) {
        self.0.push("ForceLogout");
    }

    fn list_inhibitors(&self) -> Vec<(String, String, u32)> {
        if !self.0.all().contains(&"held".to_owned()) {
            return Vec::new();
        }
        vec![
            ("org.example.Editor".into(), "Unsaved work".into(), 1),
            ("org.example.Chat".into(), "In a call".into(), 2),
        ]
    }

    #[zbus(signal)]
    async fn logout_blocked(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;
}

#[derive(Debug, zbus::DBusError)]
#[zbus(prefix = "io.liri.Fluo.Launcher.Error")]
enum LauncherError {
    #[zbus(error)]
    ZBus(zbus::Error),
    NotFound(String),
}

struct Launcher(Calls);

#[interface(name = "io.liri.Fluo.Launcher")]
impl Launcher {
    fn launch_application(&self, app_id: String, uris: Vec<String>) -> Result<(), LauncherError> {
        if app_id == "org.example.Missing" {
            return Err(LauncherError::NotFound("No such application".into()));
        }
        self.0
            .push(format!("LaunchApplication {app_id} {}", uris.join(",")));
        Ok(())
    }

    fn launch_action(&self, app_id: String, action: String) {
        self.0.push(format!("LaunchAction {app_id} {action}"));
    }
}

fn events() -> (
    mpsc::Receiver<Event>,
    impl Fn(Event) -> bool + Send + Sync + 'static,
) {
    let (sender, receiver) = mpsc::channel();
    let sender = Mutex::new(sender);
    (receiver, move |event| {
        sender.lock().unwrap().send(event).is_ok()
    })
}

fn next(events: &mpsc::Receiver<Event>) -> Event {
    events
        .recv_timeout(Duration::from_secs(10))
        .expect("an event")
}

async fn emit(connection: &Connection, path: &str, interface: &str, name: &str, body: bool) {
    if name == "PrepareForSleep" {
        connection
            .emit_signal(None::<&str>, path, interface, name, &(body,))
            .await
            .unwrap();
    } else {
        connection
            .emit_signal(None::<&str>, path, interface, name, &())
            .await
            .unwrap();
    }
}

/// The mock daemons, and the connection that owns them
async fn start_logind(bus: &Bus, calls: &Calls) -> Connection {
    let connection = bus.connect().await;
    let server = connection.object_server();
    server.at(LOGIND, Manager(calls.clone())).await.unwrap();
    server.at(SESSION, Session(calls.clone())).await.unwrap();
    connection
        .request_name("org.freedesktop.login1")
        .await
        .unwrap();
    connection
}

#[tokio::test]
async fn follows_fluo_session_and_the_login_session() {
    let dir = tempfile::tempdir().unwrap();
    let Some(bus) = Bus::start(dir.path()) else {
        eprintln!("Skipped: dbus-daemon is not installed");
        return;
    };
    let calls = Calls::default();
    let logind = start_logind(&bus, &calls).await;

    let (receiver, sink) = events();
    let service = Service::start_on(
        bus.connect().await,
        bus.connect().await,
        Some("1".into()),
        sink,
    );

    // fluo-session is not there yet, and the login session is
    assert_eq!(next(&receiver), Event::CanLogout(false));
    assert_eq!(next(&receiver), Event::CanLaunch(false));
    assert_eq!(next(&receiver), Event::LoginAvailable(true));

    let fluo = bus.connect().await;
    fluo.object_server()
        .at(
            "/io/liri/Fluo/SessionManager",
            SessionManager(calls.clone()),
        )
        .await
        .unwrap();
    fluo.object_server()
        .at("/io/liri/Fluo/Launcher", Launcher(calls.clone()))
        .await
        .unwrap();
    fluo.request_name("io.liri.Fluo.SessionManager")
        .await
        .unwrap();
    fluo.request_name("io.liri.Fluo.Launcher").await.unwrap();
    let mut seen = [next(&receiver), next(&receiver)];
    seen.sort_by_key(|event| format!("{event:?}"));
    assert_eq!(seen, [Event::CanLaunch(true), Event::CanLogout(true)]);

    // Requests go to fluo-session
    assert!(service.logout());
    assert!(service.launch_application("org.example.App", &["file:///tmp/a".to_owned()]));
    assert!(service.launch_action("org.example.App", "new-window"));
    assert!(service.launch_application("org.example.Missing", &[]));
    assert_eq!(
        next(&receiver),
        Event::LaunchFailed {
            app_id: "org.example.Missing".into(),
            message: "No such application".into()
        }
    );
    let all = calls.all();
    for call in [
        "Logout",
        "LaunchApplication org.example.App file:///tmp/a",
        "LaunchAction org.example.App new-window",
    ] {
        assert!(all.contains(&call.to_owned()), "{call} in {all:?}");
    }

    // An application calls off the logout, which only its own flag does
    calls.push("held");
    let emitter = SignalEmitter::new(&fluo, "/io/liri/Fluo/SessionManager").unwrap();
    SessionManager::logout_blocked(&emitter).await.unwrap();
    assert_eq!(
        next(&receiver),
        Event::LogoutBlockers(vec![Blocker {
            who: "org.example.Editor".into(),
            why: "Unsaved work".into()
        }])
    );
    assert_eq!(
        next(&receiver),
        Event::SwitchUserBlockers(vec![Blocker {
            who: "org.example.Chat".into(),
            why: "In a call".into()
        }])
    );
    assert_eq!(next(&receiver), Event::LogoutBlocked);
    assert!(service.force_logout());
    for _ in 0..200 {
        if calls.all().contains(&"ForceLogout".to_owned()) {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(calls.all().contains(&"ForceLogout".to_owned()));

    // Who keeps the system awake is looked for when asked
    assert!(service.refresh_sleep_blockers());
    assert_eq!(
        next(&receiver),
        Event::SleepBlockers(vec![Blocker {
            who: "Player".into(),
            why: "Playing".into()
        }])
    );

    // logind asks the shell to lock and unlock
    emit(
        &logind,
        SESSION,
        "org.freedesktop.login1.Session",
        "Lock",
        false,
    )
    .await;
    assert_eq!(next(&receiver), Event::LockRequested);
    emit(
        &logind,
        SESSION,
        "org.freedesktop.login1.Session",
        "Unlock",
        false,
    )
    .await;
    assert_eq!(next(&receiver), Event::UnlockRequested);

    // and the shell tells it whether the screen is locked
    assert!(service.set_locked_hint(true));
    assert!(service.set_locked_hint(false));
    for _ in 0..200 {
        if calls.all().contains(&"SetLockedHint false".to_owned()) {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let all = calls.all();
    assert!(all.contains(&"SetLockedHint true".to_owned()), "{all:?}");
    assert!(all.contains(&"SetLockedHint false".to_owned()), "{all:?}");

    // Sleep is delayed, and waits for the lock screen
    assert!(all.contains(&"Inhibit sleep delay".to_owned()));
    assert!(calls.holding());
    let manager = "org.freedesktop.login1.Manager";
    emit(&logind, LOGIND, manager, "PrepareForSleep", true).await;
    assert_eq!(next(&receiver), Event::LockRequested);
    assert!(calls.holding());
    assert!(service.set_locked_hint(true));
    for _ in 0..200 {
        if !calls.holding() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(!calls.holding());

    // After waking up, the next sleep is delayed again
    let taken = calls.writers.lock().unwrap().len();
    emit(&logind, LOGIND, manager, "PrepareForSleep", false).await;
    for _ in 0..200 {
        if calls.writers.lock().unwrap().len() > taken {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(calls.writers.lock().unwrap().len(), taken + 1);
    assert!(calls.holding());

    // A screen that does not lock does not keep the system awake
    assert!(service.set_locked_hint(false));
    emit(&logind, LOGIND, manager, "PrepareForSleep", true).await;
    assert_eq!(next(&receiver), Event::LockRequested);
    assert!(calls.holding());
    for _ in 0..500 {
        if !calls.holding() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(!calls.holding());
}

#[tokio::test]
async fn without_a_login_session_logind_is_left_alone() {
    let dir = tempfile::tempdir().unwrap();
    let Some(bus) = Bus::start(dir.path()) else {
        eprintln!("Skipped: dbus-daemon is not installed");
        return;
    };
    let calls = Calls::default();
    let _logind = start_logind(&bus, &calls).await;

    let (receiver, sink) = events();
    let service = Service::start_on(bus.connect().await, bus.connect().await, None, sink);
    assert_eq!(next(&receiver), Event::CanLogout(false));
    assert_eq!(next(&receiver), Event::CanLaunch(false));
    assert!(service.set_locked_hint(true));
    assert!(receiver.recv_timeout(Duration::from_millis(300)).is_err());
    assert!(calls.all().is_empty());
}

#[tokio::test]
async fn an_unknown_login_session_is_not_available() {
    let dir = tempfile::tempdir().unwrap();
    let Some(bus) = Bus::start(dir.path()) else {
        eprintln!("Skipped: dbus-daemon is not installed");
        return;
    };
    let calls = Calls::default();
    let _logind = start_logind(&bus, &calls).await;

    let (receiver, sink) = events();
    let _service = Service::start_on(
        bus.connect().await,
        bus.connect().await,
        Some("42".into()),
        sink,
    );
    assert_eq!(next(&receiver), Event::CanLogout(false));
    assert_eq!(next(&receiver), Event::CanLaunch(false));
    assert!(receiver.recv_timeout(Duration::from_millis(300)).is_err());
}
