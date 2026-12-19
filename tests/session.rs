// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! What QML sees of `Fluo.Session`, against mock fluo-session and logind on a
//! private bus that stands in for both the session bus and the system bus.

mod common;

use std::{
    fs,
    io::Write,
    sync::{Arc, Mutex},
    time::Duration,
};

use fluo_qml_tests::Qml;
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

    fn contains(&self, call: &str) -> bool {
        self.calls.lock().unwrap().iter().any(|made| made == call)
    }

    fn count(&self) -> usize {
        self.calls.lock().unwrap().len()
    }

    fn inhibitors(&self) -> usize {
        self.writers.lock().unwrap().len()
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
            return Err(fdo::Error::InvalidArgs("No such session".into()));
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
        if !self.0.contains("held") {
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

const MEMBERS: &str = r#"
    readonly property var session: Session

    // How often logind asked, and what could not be started
    property int locks: 0
    property int unlocks: 0
    property var failures: []
    property int blocked: 0

    readonly property Connections connections: Connections {
        target: root.session

        function onLockRequested() { root.locks++; }
        function onUnlockRequested() { root.unlocks++; }
        function onLaunchFailed(appId) { root.failures = root.failures.concat(appId); }
        function onLogoutBlocked() { root.blocked++; }
    }
"#;

fn main() {
    let Some(setup) = common::setup() else {
        return;
    };
    // Safety: there is no other thread yet
    unsafe { std::env::set_var("XDG_SESSION_ID", "1") };

    // The mocks answer from these threads while this one runs Qt
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();
    let calls = Calls::default();
    let logind = runtime.block_on(async {
        let logind = setup.bus.connect().await;
        let server = logind.object_server();
        server.at(LOGIND, Manager(calls.clone())).await.unwrap();
        server.at(SESSION, Session(calls.clone())).await.unwrap();
        logind.request_name("org.freedesktop.login1").await.unwrap();
        logind
    });
    // A signal of logind, with the argument of PrepareForSleep if it has one
    let emit = |connection: &Connection, name: &str, sleeping: Option<bool>| {
        runtime.block_on(async {
            match sleeping {
                Some(sleeping) => {
                    let manager = "org.freedesktop.login1.Manager";
                    connection
                        .emit_signal(None::<&str>, LOGIND, manager, name, &(sleeping,))
                        .await
                }
                None => {
                    let session = "org.freedesktop.login1.Session";
                    connection
                        .emit_signal(None::<&str>, SESSION, session, name, &())
                        .await
                }
            }
            .unwrap();
        });
    };

    let mut qml = Qml::load(&setup.modules, "Fluo.Session", MEMBERS);
    qml.wait_for("session.loginAvailable", "true");

    // It follows fluo-session
    assert_eq!(qml.eval("session.canLogout"), "false");
    assert_eq!(qml.eval("session.canLaunch"), "false");
    let _fluo = runtime.block_on(async {
        let fluo = setup.bus.connect().await;
        let server = fluo.object_server();
        server
            .at(
                "/io/liri/Fluo/SessionManager",
                SessionManager(calls.clone()),
            )
            .await
            .unwrap();
        server
            .at("/io/liri/Fluo/Launcher", Launcher(calls.clone()))
            .await
            .unwrap();
        fluo.request_name("io.liri.Fluo.SessionManager")
            .await
            .unwrap();
        fluo.request_name("io.liri.Fluo.Launcher").await.unwrap();
        fluo
    });
    qml.wait_for("session.canLogout", "true");
    qml.wait_for("session.canLaunch", "true");

    qml.eval("session.logout()");
    qml.wait_until("the logout", || calls.contains("Logout"));

    // An application calls off a logout, and the user goes on anyway
    assert_eq!(qml.eval("session.logoutBlockers.length"), "0");
    calls.push("held");
    runtime.block_on(async {
        let emitter = SignalEmitter::new(&_fluo, "/io/liri/Fluo/SessionManager").unwrap();
        SessionManager::logout_blocked(&emitter).await.unwrap();
    });
    qml.wait_for("blocked", "1");
    qml.wait_for(
        "session.logoutBlockers.map(b => b.who + ': ' + b.why).join()",
        "org.example.Editor: Unsaved work",
    );
    qml.wait_for(
        "session.switchUserBlockers.map(b => b.who + ': ' + b.why).join()",
        "org.example.Chat: In a call",
    );
    qml.eval("session.forceLogout()");
    qml.wait_until("the forced logout", || calls.contains("ForceLogout"));

    // It says who keeps the system awake
    qml.eval("session.refreshSleepBlockers()");
    qml.wait_for("session.sleepBlockers.map(b => b.who).join()", "Player");

    // It launches applications
    qml.eval("session.launchApplication('org.example.App', ['file:///tmp/a'])");
    qml.eval("session.launchAction('org.example.App', 'new-window')");
    qml.wait_until("the launches", || {
        calls.contains("LaunchApplication org.example.App file:///tmp/a")
            && calls.contains("LaunchAction org.example.App new-window")
    });
    qml.eval("session.launchApplication('org.example.Missing', [])");
    qml.wait_for("failures.join()", "org.example.Missing");

    // It relays lock and unlock
    emit(&logind, "Lock", None);
    qml.wait_for("locks", "1");
    emit(&logind, "Unlock", None);
    qml.wait_for("unlocks", "1");

    // It reports the locked hint
    qml.eval("session.lockedHint = true");
    qml.wait_until("the locked hint", || calls.contains("SetLockedHint true"));
    qml.eval("session.lockedHint = false");
    qml.wait_until("the unlocked hint", || {
        calls.contains("SetLockedHint false")
    });

    // It locks before sleep
    qml.wait_until("the delay of the sleep", || {
        calls.contains("Inhibit sleep delay") && calls.holding()
    });

    // Sleep waits for the lock screen
    qml.eval("locks = 0");
    emit(&logind, "PrepareForSleep", Some(true));
    qml.wait_for("locks", "1");
    assert!(calls.holding());
    qml.eval("session.lockedHint = true");
    qml.wait_until("the sleep to go on", || !calls.holding());

    // After waking up, the next sleep is delayed again
    let taken = calls.inhibitors();
    emit(&logind, "PrepareForSleep", Some(false));
    qml.wait_until("the next delay", || {
        calls.inhibitors() == taken + 1 && calls.holding()
    });

    // A lock screen that does not show up does not keep the system awake
    qml.eval("session.lockedHint = false");
    emit(&logind, "PrepareForSleep", Some(true));
    qml.wait_for("locks", "2");
    assert!(calls.holding());
    qml.wait_until("the sleep to stop waiting", || !calls.holding());

    // Without a login session, it leaves logind alone
    // Safety: the other threads wait on D-Bus, and do not use the environment
    unsafe { std::env::remove_var("XDG_SESSION_ID") };
    let made = calls.count();
    let mut nested = qml.load_another(&setup.modules, "Fluo.Session", MEMBERS);
    nested.run_for(Duration::from_millis(200));
    assert_eq!(nested.eval("session.loginAvailable"), "false");
    assert_eq!(calls.count(), made);
}
