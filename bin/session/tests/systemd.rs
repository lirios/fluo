// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! The session under a mock systemd user manager.

mod common;

use std::{
    sync::atomic::{AtomicU32, Ordering},
    time::Duration,
};

use common::*;
use zbus::{
    interface,
    object_server::SignalEmitter,
    zvariant::{ObjectPath, OwnedObjectPath, OwnedValue},
};

// The scope's job takes this long, so the test can see the application wait
const SCOPE_DELAY: Duration = Duration::from_millis(600);

#[derive(Debug, zbus::DBusError)]
#[zbus(prefix = "org.freedesktop.systemd1")]
enum Error {
    #[zbus(error)]
    ZBus(zbus::Error),
    NoSuchUnit(String),
}

struct Systemd {
    calls: Calls,
    jobs: AtomicU32,
}

impl Systemd {
    // Like systemd, the job is removed later, with JobRemoved
    fn job(&self, emitter: &SignalEmitter<'_>, unit: &str, delay: Duration) -> OwnedObjectPath {
        let id = self.jobs.fetch_add(1, Ordering::Relaxed) + 1;
        let path =
            OwnedObjectPath::try_from(format!("/org/freedesktop/systemd1/job/{id}")).unwrap();
        let emitter = emitter.to_owned();
        let job = path.clone();
        let unit = unit.to_owned();
        tokio::spawn(async move {
            tokio::time::sleep(delay).await;
            Systemd::job_removed(&emitter, id, job.as_ref(), &unit, "done")
                .await
                .unwrap();
        });
        path
    }
}

#[interface(name = "org.freedesktop.systemd1.Manager")]
impl Systemd {
    fn set_environment(&self, assignments: Vec<String>) {
        self.calls
            .push(format!("SetEnvironment {}", assignments.join(" ")));
    }

    fn unset_environment(&self, names: Vec<String>) {
        self.calls
            .push(format!("UnsetEnvironment {}", names.join(" ")));
    }

    fn subscribe(&self) {
        self.calls.push("Subscribe");
    }

    fn get_unit(&self, name: String) -> Result<OwnedObjectPath, Error> {
        Err(Error::NoSuchUnit(format!("Unit {name} not loaded.")))
    }

    fn start_unit(
        &self,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
        name: String,
        mode: String,
    ) -> OwnedObjectPath {
        self.calls.push(format!("StartUnit {name} {mode}"));
        self.job(&emitter, &name, Duration::from_millis(50))
    }

    #[allow(clippy::type_complexity)]
    fn start_transient_unit(
        &self,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
        name: String,
        mode: String,
        properties: Vec<(String, OwnedValue)>,
        _aux: Vec<(String, Vec<(String, OwnedValue)>)>,
    ) -> OwnedObjectPath {
        let mut call = format!("StartTransientUnit {name} {mode}");
        for (key, value) in properties {
            call.push_str(&format!(" {key}={}", *value));
        }
        self.calls.push(call);
        self.job(&emitter, &name, SCOPE_DELAY)
    }

    #[zbus(signal)]
    async fn job_removed(
        emitter: &SignalEmitter<'_>,
        id: u32,
        job: ObjectPath<'_>,
        unit: &str,
        result: &str,
    ) -> zbus::Result<()>;
}

#[tokio::test]
async fn starts_the_session_target_and_scopes_applications() {
    let Some(fixture) = Fixture::new() else {
        return;
    };
    let calls = Calls::default();
    let mock = mock_connection(&fixture.bus).await;
    let systemd = Systemd {
        calls: calls.clone(),
        jobs: AtomicU32::new(0),
    };
    mock.object_server()
        .at("/org/freedesktop/systemd1", systemd)
        .await
        .unwrap();
    mock.request_name("org.freedesktop.systemd1").await.unwrap();

    let connection = fixture.bus.connect().await;
    let mut session = fixture.session(&[]);
    wait_for_name(&connection, LAUNCHER).await;
    calls
        .wait_for("StartUnit fluo-session.target replace")
        .await;

    // systemd learns the environment before the graphical session starts
    let environment = calls.wait_for("SetEnvironment").await;
    assert!(
        environment.contains(" WAYLAND_DISPLAY=wayland-test"),
        "{environment}"
    );
    assert!(
        environment.contains(" XDG_CURRENT_DESKTOP=Fluo"),
        "{environment}"
    );
    assert!(
        calls.position("SetEnvironment").unwrap()
            < calls.position("StartUnit fluo-session.target").unwrap()
    );
    assert!(calls.position("Subscribe").is_some());

    // Autostart belongs to systemd-xdg-autostart-generator now
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(!fixture.path("autostart.env").exists());

    // The application waits until it is in its scope
    let launch = {
        let connection = connection.clone();
        tokio::spawn(async move { launch(&connection, PROBE_ID, &[]).await })
    };
    let scope = calls.wait_for("StartTransientUnit").await;
    assert!(
        scope.starts_with("StartTransientUnit app-fluo-org.example.Probe-"),
        "{scope}"
    );
    assert!(scope.contains(".scope fail "), "{scope}");
    assert!(
        scope.contains("PartOf=[\"graphical-session.target\"]"),
        "{scope}"
    );
    assert!(scope.contains("Slice=\"app.slice\""), "{scope}");
    let pid = scope
        .split(".scope")
        .next()
        .and_then(|name| name.rsplit('-').next())
        .unwrap()
        .to_owned();
    assert!(scope.contains(&format!("PIDs=[uint32 {pid}]")), "{scope}");
    tokio::time::sleep(SCOPE_DELAY / 3).await;
    assert!(!fixture.path("launched.env").exists());

    launch.await.unwrap().unwrap();
    let launched = fixture.env_of("launched.env").await;
    assert_eq!(launched["WAYLAND_DISPLAY"], "wayland-test");

    assert!(fixture.logout().await.success());
    assert!(wait_for_exit(&mut session).await.success());
    let shutdown = calls
        .position("StartUnit fluo-session-shutdown.target replace-irreversibly")
        .unwrap();
    let unset = calls.position("UnsetEnvironment").unwrap();
    assert!(shutdown < unset);
    assert!(calls.all()[unset].contains("WAYLAND_DISPLAY"));
    assert!(fixture.log().contains(&"compositor-stopped".to_owned()));
}

#[tokio::test]
async fn no_systemd_runs_autostart_instead() {
    let Some(fixture) = Fixture::new() else {
        return;
    };
    let calls = Calls::default();
    let mock = mock_connection(&fixture.bus).await;
    let systemd = Systemd {
        calls: calls.clone(),
        jobs: AtomicU32::new(0),
    };
    mock.object_server()
        .at("/org/freedesktop/systemd1", systemd)
        .await
        .unwrap();
    mock.request_name("org.freedesktop.systemd1").await.unwrap();

    let connection = fixture.bus.connect().await;
    let mut session = fixture.session(&["--no-systemd"]);
    wait_for_name(&connection, MANAGER).await;
    fixture.env_of("autostart.env").await;

    assert!(fixture.logout().await.success());
    assert!(wait_for_exit(&mut session).await.success());
    assert!(calls.all().is_empty(), "{:?}", calls.all());
}
