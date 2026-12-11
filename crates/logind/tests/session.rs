// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! Finding a login session and controlling it, against a mock logind.

mod common;

use std::{
    os::fd::AsFd,
    sync::{Arc, Mutex},
    time::Duration,
};

use common::Bus;
use fluo_logind::{
    FoundSession, ManagerProxy, ManagerProxyBlocking, SeatProxyBlocking, SessionProxy,
    SessionProxyBlocking, blocking,
    controller::{Controller, Event, PauseKind},
    find_session,
};
use futures_util::StreamExt;
use zbus::{
    Connection, fdo, interface,
    object_server::SignalEmitter,
    zvariant::{Fd, OwnedFd, OwnedObjectPath},
};

const SESSION_PATH: &str = "/org/freedesktop/login1/session/_31";
const SEAT_PATH: &str = "/org/freedesktop/login1/seat/seat0";

#[derive(Clone, Default)]
struct Calls(Arc<Mutex<Vec<String>>>);

impl Calls {
    fn push(&self, call: impl Into<String>) {
        self.0.lock().unwrap().push(call.into());
    }

    fn all(&self) -> Vec<String> {
        self.0.lock().unwrap().clone()
    }

    /// Waits for calls that get no reply
    async fn wait_for(&self, call: &str) {
        for _ in 0..200 {
            if self.all().iter().any(|c| c == call) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("{call} never came: {:?}", self.all());
    }
}

fn path(path: &str) -> OwnedObjectPath {
    OwnedObjectPath::try_from(path).unwrap()
}

struct Manager {
    calls: Calls,
}

#[interface(name = "org.freedesktop.login1.Manager")]
impl Manager {
    fn get_session(&self, id: String) -> fdo::Result<OwnedObjectPath> {
        self.calls.push(format!("GetSession {id}"));
        match id.as_str() {
            "1" => Ok(path(SESSION_PATH)),
            _ => Err(fdo::Error::Failed(format!("No session '{id}' known"))),
        }
    }

    #[zbus(name = "GetSessionByPID")]
    fn get_session_by_pid(&self, pid: u32) -> OwnedObjectPath {
        assert_eq!(pid, std::process::id());
        self.calls.push("GetSessionByPID");
        path(SESSION_PATH)
    }

    #[zbus(signal)]
    async fn prepare_for_sleep(emitter: &SignalEmitter<'_>, start: bool) -> zbus::Result<()>;
}

struct Session {
    calls: Calls,
    active: bool,
}

#[interface(name = "org.freedesktop.login1.Session")]
impl Session {
    fn take_control(&self, force: bool) {
        self.calls.push(format!("TakeControl {force}"));
    }

    fn release_control(&self) {
        self.calls.push("ReleaseControl");
    }

    fn set_type(&self, type_: String) {
        self.calls.push(format!("SetType {type_}"));
    }

    fn take_device(&self, major: u32, minor: u32) -> (OwnedFd, bool) {
        self.calls.push(format!("TakeDevice {major} {minor}"));
        let (reader, _writer) = std::io::pipe().unwrap();
        (std::os::fd::OwnedFd::from(reader).into(), true)
    }

    fn release_device(&self, major: u32, minor: u32) {
        self.calls.push(format!("ReleaseDevice {major} {minor}"));
    }

    fn pause_device_complete(&self, major: u32, minor: u32) {
        self.calls
            .push(format!("PauseDeviceComplete {major} {minor}"));
    }

    fn set_brightness(&self, subsystem: String, name: String, brightness: u32) {
        self.calls
            .push(format!("SetBrightness {subsystem} {name} {brightness}"));
    }

    #[zbus(signal)]
    async fn pause_device(
        emitter: &SignalEmitter<'_>,
        major: u32,
        minor: u32,
        type_: &str,
    ) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn resume_device(
        emitter: &SignalEmitter<'_>,
        major: u32,
        minor: u32,
        fd: Fd<'_>,
    ) -> zbus::Result<()>;

    #[zbus(property)]
    fn id(&self) -> String {
        "1".into()
    }

    #[zbus(property)]
    fn active(&self) -> bool {
        self.active
    }

    #[zbus(property)]
    fn seat(&self) -> (String, OwnedObjectPath) {
        ("seat0".into(), path(SEAT_PATH))
    }

    #[zbus(property, name = "VTNr")]
    fn vtnr(&self) -> u32 {
        2
    }
}

struct Seat {
    calls: Calls,
}

#[interface(name = "org.freedesktop.login1.Seat")]
impl Seat {
    fn switch_to(&self, vtnr: u32) {
        self.calls.push(format!("SwitchTo {vtnr}"));
    }

    #[zbus(property)]
    fn id(&self) -> String {
        "seat0".into()
    }

    #[zbus(property, name = "CanTTY")]
    fn can_tty(&self) -> bool {
        true
    }
}

/// A mock logind on its own bus, and the calls it got
async fn logind(bus: &Bus) -> (Connection, Calls) {
    let calls = Calls::default();
    let service = bus.connect().await;
    let server = service.object_server();
    let manager = Manager {
        calls: calls.clone(),
    };
    server.at("/org/freedesktop/login1", manager).await.unwrap();
    let session = Session {
        calls: calls.clone(),
        active: true,
    };
    server.at(SESSION_PATH, session).await.unwrap();
    let seat = Seat {
        calls: calls.clone(),
    };
    server.at(SEAT_PATH, seat).await.unwrap();
    service
        .request_name("org.freedesktop.login1")
        .await
        .unwrap();
    (service, calls)
}

#[tokio::test]
async fn finds_the_session_by_id_or_process() {
    let dir = tempfile::tempdir().unwrap();
    let Some(bus) = Bus::start(dir.path()) else {
        eprintln!("Skipped: dbus-daemon is not installed");
        return;
    };
    let (_service, calls) = logind(&bus).await;

    let client = bus.connect().await;
    let manager = ManagerProxy::new(&client).await.unwrap();
    let found = find_session(&manager, Some("1")).await.unwrap();
    assert_eq!(
        found,
        FoundSession {
            path: path(SESSION_PATH),
            by_pid: false,
        }
    );
    let found = find_session(&manager, None).await.unwrap();
    assert!(found.by_pid);
    assert_eq!(found.path, path(SESSION_PATH));
    // A session named but unknown is an error, not another session
    assert!(find_session(&manager, Some("7")).await.is_err());

    let client = bus.connect_blocking();
    let manager = ManagerProxyBlocking::new(&client).unwrap();
    let found = blocking::find_session(&manager, Some("1")).unwrap();
    assert!(!found.by_pid);
    assert!(blocking::find_session(&manager, None).unwrap().by_pid);

    assert_eq!(
        calls.all(),
        [
            "GetSession 1",
            "GetSessionByPID",
            "GetSession 7",
            "GetSession 1",
            "GetSessionByPID",
        ]
    );
}

#[tokio::test]
async fn controls_the_session_and_its_seat() {
    let dir = tempfile::tempdir().unwrap();
    let Some(bus) = Bus::start(dir.path()) else {
        eprintln!("Skipped: dbus-daemon is not installed");
        return;
    };
    let (_service, calls) = logind(&bus).await;

    // The compositor has no async runtime
    let client = bus.connect_blocking();
    let session = SessionProxyBlocking::builder(&client)
        .path(SESSION_PATH)
        .unwrap()
        .build()
        .unwrap();
    assert!(session.active().unwrap());
    assert_eq!(session.vtnr().unwrap(), 2);
    let (seat_id, seat_path) = session.seat().unwrap();
    assert_eq!(seat_id, "seat0");
    session.take_control(false).unwrap();
    session.set_type("wayland").unwrap();
    let (fd, paused) = session.take_device(226, 0).unwrap();
    assert!(paused);
    assert!(fd.as_fd().try_clone_to_owned().is_ok());
    session.release_device(226, 0).unwrap();
    session.release_control().unwrap();

    let seat = SeatProxyBlocking::builder(&client)
        .path(seat_path)
        .unwrap()
        .build()
        .unwrap();
    assert!(seat.can_tty().unwrap());
    assert_eq!(seat.id().unwrap(), "seat0");
    seat.switch_to(3).unwrap();

    assert_eq!(
        calls.all(),
        [
            "TakeControl false",
            "SetType wayland",
            "TakeDevice 226 0",
            "ReleaseDevice 226 0",
            "ReleaseControl",
            "SwitchTo 3",
        ]
    );

    // These get no reply, so they never wait for logind
    session.pause_device_complete(226, 0).unwrap();
    session
        .set_brightness("backlight", "intel_backlight", 42)
        .unwrap();
    calls.wait_for("PauseDeviceComplete 226 0").await;
    calls
        .wait_for("SetBrightness backlight intel_backlight 42")
        .await;
}

#[tokio::test]
async fn receives_device_and_sleep_signals() {
    let dir = tempfile::tempdir().unwrap();
    let Some(bus) = Bus::start(dir.path()) else {
        eprintln!("Skipped: dbus-daemon is not installed");
        return;
    };
    let (service, _calls) = logind(&bus).await;

    let client = bus.connect().await;
    let session = SessionProxy::builder(&client)
        .path(SESSION_PATH)
        .unwrap()
        .build()
        .await
        .unwrap();
    let manager = ManagerProxy::new(&client).await.unwrap();
    let mut paused = session.receive_pause_device().await.unwrap();
    let mut resumed = session.receive_resume_device().await.unwrap();
    let mut sleep = manager.receive_prepare_for_sleep().await.unwrap();

    let server = service.object_server();
    let session_iface = server.interface::<_, Session>(SESSION_PATH).await.unwrap();
    let emitter = session_iface.signal_emitter();
    Session::pause_device(emitter, 13, 64, "force")
        .await
        .unwrap();
    let (reader, _writer) = std::io::pipe().unwrap();
    Session::resume_device(emitter, 13, 64, Fd::from(&reader))
        .await
        .unwrap();
    let manager_iface = server
        .interface::<_, Manager>("/org/freedesktop/login1")
        .await
        .unwrap();
    Manager::prepare_for_sleep(manager_iface.signal_emitter(), false)
        .await
        .unwrap();

    let signal = paused.next().await.unwrap();
    let args = signal.args().unwrap();
    assert_eq!((args.major, args.minor, args.type_), (13, 64, "force"));
    let signal = resumed.next().await.unwrap();
    let args = signal.args().unwrap();
    assert_eq!((args.major, args.minor), (13, 64));
    assert!(args.fd.as_fd().try_clone_to_owned().is_ok());
    let signal = sleep.next().await.unwrap();
    assert!(!signal.args().unwrap().start);
}

#[tokio::test]
async fn controls_the_session_like_a_compositor() {
    let dir = tempfile::tempdir().unwrap();
    let Some(bus) = Bus::start(dir.path()) else {
        eprintln!("Skipped: dbus-daemon is not installed");
        return;
    };
    let (service, calls) = logind(&bus).await;

    let client = bus.connect_blocking();
    let controller = Controller::take(&client, Some("1")).unwrap();
    assert_eq!(controller.seat(), "seat0");
    assert_eq!((controller.id(), controller.vtnr()), ("1", 2));
    assert_eq!(controller.path().as_str(), SESSION_PATH);
    assert!(controller.is_active());
    controller.set_type("wayland").unwrap();

    // Devices are opened by their numbers, and given back by their descriptor
    let fd = controller.open(std::path::Path::new("/dev/null")).unwrap();
    assert!(
        rustix::io::fcntl_getfd(&fd)
            .unwrap()
            .contains(rustix::io::FdFlags::CLOEXEC)
    );
    controller.close(fd).unwrap();
    controller.switch_to(4).unwrap();
    assert_eq!(
        calls.all(),
        [
            "GetSession 1",
            "TakeControl false",
            "SetType wayland",
            // /dev/null is device 1:3
            "TakeDevice 1 3",
            "ReleaseDevice 1 3",
            "SwitchTo 4",
        ]
    );

    let (events, received) = std::sync::mpsc::channel();
    controller
        .watch(move |event| events.send(event).is_ok())
        .unwrap();
    let server = service.object_server();
    let session = server.interface::<_, Session>(SESSION_PATH).await.unwrap();
    // The match rules take a moment to reach the bus
    tokio::time::sleep(Duration::from_millis(200)).await;
    Session::pause_device(session.signal_emitter(), 226, 1, "pause")
        .await
        .unwrap();
    session.get_mut().await.active = false;
    session
        .get()
        .await
        .active_changed(session.signal_emitter())
        .await
        .unwrap();
    let manager = server
        .interface::<_, Manager>("/org/freedesktop/login1")
        .await
        .unwrap();
    Manager::prepare_for_sleep(manager.signal_emitter(), true)
        .await
        .unwrap();

    let next = || received.recv_timeout(Duration::from_secs(5)).unwrap();
    let mut events = vec![next(), next(), next()];
    // The session and the manager are watched on different threads
    events.sort_by_key(|event| format!("{event:?}"));
    assert_eq!(
        events,
        [
            Event::Active(false),
            Event::PauseDevice {
                major: 226,
                minor: 1,
                kind: PauseKind::Pause,
            },
            Event::PrepareForSleep(true),
        ]
    );
    assert!(!controller.is_active());
}

#[tokio::test]
async fn an_unknown_session_cannot_be_controlled() {
    let dir = tempfile::tempdir().unwrap();
    let Some(bus) = Bus::start(dir.path()) else {
        eprintln!("Skipped: dbus-daemon is not installed");
        return;
    };
    let (_service, calls) = logind(&bus).await;
    let client = bus.connect_blocking();
    // The mock only knows session 1
    assert!(Controller::take(&client, Some("9")).is_err());
    assert_eq!(calls.all(), ["GetSession 9"]);
}
