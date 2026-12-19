// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! The session in a login session of a mock logind.

mod common;

use std::{
    fs,
    io::Write,
    os::unix::fs::MetadataExt,
    sync::{Arc, Mutex},
    time::Duration,
};

use common::*;
use futures_util::StreamExt;
use zbus::{
    Connection, fdo, interface,
    object_server::SignalEmitter,
    zvariant::{OwnedFd, OwnedObjectPath},
};

const SESSION_PATH: &str = "/org/freedesktop/login1/session/_31";
/// An application that asks for a lock and leaves without waiting
const LEAVER: &str = "org.example.Leaver";

/// The write ends of the inhibitor pipes, to see when the session lets go
type Inhibitors = Arc<Mutex<Vec<(String, std::fs::File)>>>;

struct Manager {
    calls: Calls,
    inhibitors: Inhibitors,
}

#[interface(name = "org.freedesktop.login1.Manager")]
impl Manager {
    fn get_session(&self, id: String) -> fdo::Result<OwnedObjectPath> {
        self.calls.push(format!("GetSession {id}"));
        match id.as_str() {
            "1" => Ok(OwnedObjectPath::try_from(SESSION_PATH).unwrap()),
            _ => Err(fdo::Error::Failed(format!("No session '{id}' known"))),
        }
    }

    #[zbus(name = "GetSessionByPID")]
    fn get_session_by_pid(&self, _pid: u32) -> OwnedObjectPath {
        self.calls.push("GetSessionByPID");
        OwnedObjectPath::try_from(SESSION_PATH).unwrap()
    }

    async fn inhibit(&self, what: String, who: String, _why: String, mode: String) -> OwnedFd {
        let call = format!("Inhibit {what} {mode}");
        self.calls.push(call.clone());
        // Long enough for that caller to be gone before it has the lock
        if who == LEAVER {
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
        let (reader, writer) = std::io::pipe().unwrap();
        let writer = std::fs::File::from(std::os::fd::OwnedFd::from(writer));
        self.inhibitors.lock().unwrap().push((call, writer));
        std::os::fd::OwnedFd::from(reader).into()
    }

    #[zbus(signal)]
    async fn prepare_for_shutdown(emitter: &SignalEmitter<'_>, start: bool) -> zbus::Result<()>;
}

struct Session {
    calls: Calls,
    locked: bool,
}

#[interface(name = "org.freedesktop.login1.Session")]
impl Session {
    fn lock(&self) {
        self.calls.push("Lock");
    }

    fn set_idle_hint(&self, idle: bool) {
        self.calls.push(format!("SetIdleHint {idle}"));
    }

    #[zbus(property)]
    fn id(&self) -> String {
        "1".into()
    }

    #[zbus(property)]
    fn locked_hint(&self) -> bool {
        self.locked
    }

    #[zbus(property)]
    fn idle_hint(&self) -> bool {
        false
    }

    #[zbus(property)]
    fn idle_since_hint_monotonic(&self) -> u64 {
        0
    }
}

async fn logind(fixture: &Fixture) -> (Connection, Calls, Inhibitors) {
    let calls = Calls::default();
    let inhibitors = Inhibitors::default();
    let connection = mock_connection(&fixture.system).await;
    let manager = Manager {
        calls: calls.clone(),
        inhibitors: inhibitors.clone(),
    };
    let session = Session {
        calls: calls.clone(),
        locked: false,
    };
    connection
        .object_server()
        .at("/org/freedesktop/login1", manager)
        .await
        .unwrap();
    connection
        .object_server()
        .at(SESSION_PATH, session)
        .await
        .unwrap();
    connection
        .request_name("org.freedesktop.login1")
        .await
        .unwrap();
    (connection, calls, inhibitors)
}

// Whether the session still holds the read end of an inhibitor pipe
fn held(file: &mut std::fs::File) -> bool {
    file.write_all(b"x").is_ok()
}

#[tokio::test]
async fn takes_inhibitors_and_follows_the_login_session() {
    let Some(fixture) = Fixture::new() else {
        return;
    };
    let (logind, calls, inhibitors) = logind(&fixture).await;
    let connection = fixture.bus.connect().await;
    let mut session = fixture.session(&["--no-systemd"]);
    wait_for_name(&connection, MANAGER).await;
    wait_for_name(&connection, "org.freedesktop.ScreenSaver").await;

    // Found from its process, so its children are told which session it is
    calls.wait_for("GetSessionByPID").await;
    let autostart = fixture.env_of("autostart.env").await;
    assert_eq!(autostart["XDG_SESSION_ID"], "1");
    // The compositor too, which must find the login session, and has no
    // display to run in
    let compositor = fixture.env_of("compositor.env").await;
    assert_eq!(compositor["XDG_SESSION_ID"], "1");
    assert!(!compositor.contains_key("WAYLAND_DISPLAY"));
    assert!(!compositor.contains_key("DISPLAY"));
    assert!(calls.position("SetIdleHint false").is_some());
    assert!(
        calls.position("Inhibit shutdown delay").is_some(),
        "{:?}",
        calls.all()
    );
    // Keys and the lid stay with logind until the compositor handles them,
    // and sleep is the shell's
    for what in ["handle-power-key", "handle-lid-switch", "Inhibit sleep"] {
        assert!(
            calls.all().iter().all(|call| !call.contains(what)),
            "{what} in {:?}",
            calls.all()
        );
    }

    // Children of the session do not keep inhibitors
    let pipes: Vec<u64> = inhibitors
        .lock()
        .unwrap()
        .iter()
        .map(|(_, file)| file.metadata().unwrap().ino())
        .collect();
    for pid in fs::read_to_string(fixture.path("pids")).unwrap().lines() {
        for fd in fs::read_dir(format!("/proc/{pid}/fd")).unwrap().flatten() {
            let target = fs::read_link(fd.path()).unwrap_or_default();
            for ino in &pipes {
                assert_ne!(target.to_string_lossy(), format!("pipe:[{ino}]"), "{pid}");
            }
        }
    }

    // ScreenSaver locks through logind, and follows LockedHint
    let screensaver = zbus::Proxy::new(
        &connection,
        "org.freedesktop.ScreenSaver",
        "/org/freedesktop/ScreenSaver",
        "org.freedesktop.ScreenSaver",
    )
    .await
    .unwrap();
    let mut active_changed = screensaver.receive_signal("ActiveChanged").await.unwrap();
    let _: () = screensaver.call("Lock", &()).await.unwrap();
    calls.wait_for("Lock").await;
    let active: bool = screensaver.call("GetActive", &()).await.unwrap();
    assert!(!active);

    let iface = logind
        .object_server()
        .interface::<_, Session>(SESSION_PATH)
        .await
        .unwrap();
    iface.get_mut().await.locked = true;
    iface
        .get()
        .await
        .locked_hint_changed(iface.signal_emitter())
        .await
        .unwrap();
    let signal = tokio::time::timeout(Duration::from_secs(5), active_changed.next())
        .await
        .unwrap()
        .unwrap();
    let (active,): (bool,) = signal.body().deserialize().unwrap();
    assert!(active);
    let active: bool = screensaver.call("GetActive", &()).await.unwrap();
    assert!(active);

    // Idle inhibitors go to logind, and come back
    let cookie: u32 = screensaver
        .call("Inhibit", &("org.example.Player", "Playing a video"))
        .await
        .unwrap();
    assert!(cookie > 0);
    calls.wait_for("Inhibit idle block").await;
    let _: () = screensaver.call("UnInhibit", &(cookie,)).await.unwrap();
    {
        let mut inhibitors = inhibitors.lock().unwrap();
        let (_, idle) = inhibitors
            .iter_mut()
            .find(|(call, _)| call == "Inhibit idle block")
            .unwrap();
        assert!(!held(idle));
    }

    // The system shutting down ends the session, which then lets go
    let manager = logind
        .object_server()
        .interface::<_, Manager>("/org/freedesktop/login1")
        .await
        .unwrap();
    Manager::prepare_for_shutdown(manager.signal_emitter(), true)
        .await
        .unwrap();
    assert!(wait_for_exit(&mut session).await.success());
    assert!(fixture.log().contains(&"autostart-stopped".to_owned()));
    for (call, file) in inhibitors.lock().unwrap().iter_mut() {
        assert!(!held(file), "{call} is still held");
    }
}

#[tokio::test]
async fn uses_the_session_named_by_the_environment() {
    let Some(mut fixture) = Fixture::new() else {
        return;
    };
    let (_logind, calls, _inhibitors) = logind(&fixture).await;
    fixture.env.insert("XDG_SESSION_ID".into(), "1".into());
    let connection = fixture.bus.connect().await;
    let mut session = fixture.session(&["--no-systemd"]);
    wait_for_name(&connection, MANAGER).await;

    calls.wait_for("GetSession 1").await;
    assert!(calls.position("GetSessionByPID").is_none());

    assert!(fixture.logout().await.success());
    assert!(wait_for_exit(&mut session).await.success());
}

#[tokio::test]
async fn an_unknown_session_is_not_fatal() {
    let Some(mut fixture) = Fixture::new() else {
        return;
    };
    let (_logind, calls, _inhibitors) = logind(&fixture).await;
    fixture.env.insert("XDG_SESSION_ID".into(), "42".into());
    let connection = fixture.bus.connect().await;
    let mut session = fixture.session(&["--no-systemd"]);
    wait_for_name(&connection, MANAGER).await;
    fixture.env_of("autostart.env").await;

    assert!(calls.position("Inhibit").is_none());
    assert!(fixture.logout().await.success());
    assert!(wait_for_exit(&mut session).await.success());
}

#[tokio::test]
async fn keeps_no_lock_for_a_program_that_left_before_it_had_it() {
    let Some(fixture) = Fixture::new() else {
        return;
    };
    let (_logind, calls, inhibitors) = logind(&fixture).await;
    let connection = fixture.bus.connect().await;
    let mut session = fixture.session(&["--no-systemd"]);
    wait_for_name(&connection, MANAGER).await;

    for (name, path, lock) in [
        (
            "org.freedesktop.ScreenSaver",
            "/org/freedesktop/ScreenSaver",
            "Inhibit idle block",
        ),
        (
            "org.freedesktop.PowerManagement.Inhibit",
            "/org/freedesktop/PowerManagement/Inhibit",
            "Inhibit sleep block-weak",
        ),
    ] {
        wait_for_name(&connection, name).await;
        let leaver = fixture.bus.connect().await;
        let call = zbus::Message::method_call(path, "Inhibit")
            .unwrap()
            .destination(name)
            .unwrap()
            .interface(name)
            .unwrap()
            .with_flags(zbus::message::Flags::NoReplyExpected)
            .unwrap()
            .build(&(LEAVER, "Leaving"))
            .unwrap();
        leaver.send(&call).await.unwrap();
        calls.wait_for(lock).await;
        leaver.close().await.unwrap();

        let released = async {
            loop {
                let released = inhibitors
                    .lock()
                    .unwrap()
                    .iter_mut()
                    .find(|(call, _)| call == lock)
                    .is_some_and(|(_, file)| !held(file));
                if released {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        };
        tokio::time::timeout(Duration::from_secs(5), released)
            .await
            .unwrap_or_else(|_| panic!("{lock} is still held"));
    }

    assert!(fixture.logout().await.success());
    assert!(wait_for_exit(&mut session).await.success());
}
