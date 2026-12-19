// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! The session without systemd and without logind.

mod common;

use std::{fs, time::Duration};

use common::*;
use futures_util::StreamExt;
use zbus::{Connection, Proxy, proxy::SignalStream};

/// A connection the session asks before it ends, and what it is told
async fn client(fixture: &Fixture) -> (Proxy<'static>, SignalStream<'static>) {
    let connection: Connection = fixture.bus.connect().await;
    let manager = Proxy::new(
        &connection,
        MANAGER,
        "/io/liri/Fluo/SessionManager",
        MANAGER,
    )
    .await
    .unwrap();
    let states = manager.receive_signal("SessionStateChanged").await.unwrap();
    manager
        .call::<_, _, ()>("RegisterClient", &())
        .await
        .unwrap();
    (manager, states)
}

async fn next_state(states: &mut SignalStream<'_>) -> u32 {
    let signal = tokio::time::timeout(Duration::from_secs(10), states.next())
        .await
        .expect("no signal came")
        .unwrap();
    signal.body().deserialize().unwrap()
}

#[tokio::test]
async fn asks_its_clients_before_it_ends() {
    let Some(fixture) = Fixture::new() else {
        return;
    };
    let connection = fixture.bus.connect().await;
    let mut session = fixture.session(&["--no-systemd"]);
    wait_for_name(&connection, MANAGER).await;
    fixture.env_of("autostart.env").await;
    let (manager, mut states) = client(&fixture).await;
    // One that leaves is not waited for
    drop(client(&fixture).await);

    assert!(fixture.logout().await.success());
    assert_eq!(next_state(&mut states).await, 2);
    // Everything runs until the client answers
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(session.try_wait().unwrap().is_none());
    assert!(fixture.log().is_empty(), "{:?}", fixture.log());

    let answered = tokio::time::Instant::now();
    manager
        .call::<_, _, ()>("QueryEndResponse", &())
        .await
        .unwrap();
    assert_eq!(next_state(&mut states).await, 3);
    assert!(wait_for_exit(&mut session).await.success());
    // Well before the time the session gives up
    assert!(answered.elapsed() < Duration::from_millis(1500));
}

#[tokio::test]
async fn an_application_can_call_off_a_logout() {
    let Some(fixture) = Fixture::new() else {
        return;
    };
    let connection = fixture.bus.connect().await;
    let mut session = fixture.session(&["--no-systemd"]);
    wait_for_name(&connection, MANAGER).await;
    fixture.env_of("autostart.env").await;
    let (manager, mut states) = client(&fixture).await;
    let mut blocked = manager.receive_signal("LogoutBlocked").await.unwrap();

    // As an application does when it hears that the session is about to end
    assert!(fixture.logout().await.success());
    assert_eq!(next_state(&mut states).await, 2);
    let cookie: u32 = manager
        .call("Inhibit", &("org.example.Editor", "Unsaved work", 1u32))
        .await
        .unwrap();
    manager
        .call::<_, _, ()>("QueryEndResponse", &())
        .await
        .unwrap();
    assert_eq!(next_state(&mut states).await, 1);
    tokio::time::timeout(Duration::from_secs(10), blocked.next())
        .await
        .expect("no LogoutBlocked")
        .unwrap();
    assert!(session.try_wait().unwrap().is_none());
    assert!(fixture.log().is_empty(), "{:?}", fixture.log());

    let held: Vec<(String, String, u32)> = manager.call("ListInhibitors", &()).await.unwrap();
    assert_eq!(
        held,
        [("org.example.Editor".into(), "Unsaved work".into(), 1)]
    );
    manager
        .call::<_, _, ()>("Uninhibit", &(cookie,))
        .await
        .unwrap();
    let held: Vec<(String, String, u32)> = manager.call("ListInhibitors", &()).await.unwrap();
    assert!(held.is_empty());

    // The user goes on anyway
    let _: u32 = manager
        .call("Inhibit", &("org.example.Editor", "Unsaved work", 1u32))
        .await
        .unwrap();
    manager.call::<_, _, ()>("ForceLogout", &()).await.unwrap();
    assert_eq!(next_state(&mut states).await, 2);
    manager
        .call::<_, _, ()>("QueryEndResponse", &())
        .await
        .unwrap();
    assert_eq!(next_state(&mut states).await, 3);
    assert!(wait_for_exit(&mut session).await.success());
}

#[tokio::test]
async fn serves_power_management_inhibitors() {
    let Some(fixture) = Fixture::new() else {
        return;
    };
    let connection = fixture.bus.connect().await;
    let mut session = fixture.session(&["--no-systemd"]);
    let name = "org.freedesktop.PowerManagement.Inhibit";
    wait_for_name(&connection, name).await;
    let inhibit = Proxy::new(
        &connection,
        "org.freedesktop.PowerManagement",
        "/org/freedesktop/PowerManagement/Inhibit",
        name,
    )
    .await
    .unwrap();
    let mut changes = inhibit.receive_signal("HasInhibitChanged").await.unwrap();
    let mut changed = async || {
        let signal = tokio::time::timeout(Duration::from_secs(10), changes.next())
            .await
            .expect("no signal came")
            .unwrap();
        signal.body().deserialize::<bool>().unwrap()
    };

    // Held by a program that then leaves the bus
    let other = fixture.bus.connect().await;
    let leaving = Proxy::new(&other, name, inhibit.path().clone(), name)
        .await
        .unwrap();
    let _: u32 = leaving
        .call("Inhibit", &("Player", "Playing"))
        .await
        .unwrap();
    assert!(changed().await);
    assert!(inhibit.call::<_, _, bool>("HasInhibit", &()).await.unwrap());
    drop(leaving);
    drop(other);
    assert!(!changed().await);

    let cookie: u32 = inhibit
        .call("Inhibit", &("Player", "Playing"))
        .await
        .unwrap();
    assert!(changed().await);
    inhibit
        .call::<_, _, ()>("UnInhibit", &(cookie,))
        .await
        .unwrap();
    assert!(!changed().await);
    assert!(!inhibit.call::<_, _, bool>("HasInhibit", &()).await.unwrap());

    assert!(fixture.logout().await.success());
    assert!(wait_for_exit(&mut session).await.success());
}

#[tokio::test]
async fn ends_without_a_client_that_does_not_answer() {
    let Some(fixture) = Fixture::new() else {
        return;
    };
    let connection = fixture.bus.connect().await;
    let mut session = fixture.session(&["--no-systemd"]);
    wait_for_name(&connection, MANAGER).await;
    fixture.env_of("autostart.env").await;
    let (_manager, mut states) = client(&fixture).await;

    assert!(fixture.logout().await.success());
    assert_eq!(next_state(&mut states).await, 2);
    assert_eq!(next_state(&mut states).await, 3);
    assert!(wait_for_exit(&mut session).await.success());
    assert!(fixture.log().contains(&"autostart-stopped".to_owned()));
}

#[tokio::test]
async fn runs_launches_and_logs_out_in_order() {
    let Some(fixture) = Fixture::new() else {
        return;
    };
    let connection = fixture.bus.connect().await;
    let mut session = fixture.session(&["--no-systemd"]);
    wait_for_name(&connection, MANAGER).await;
    wait_for_name(&connection, LAUNCHER).await;

    // Autostart runs what is meant for Fluo, with the compositor's display
    let autostart = fixture.env_of("autostart.env").await;
    assert_eq!(autostart["WAYLAND_DISPLAY"], "wayland-test");
    assert_eq!(autostart["XDG_CURRENT_DESKTOP"], "Fluo");
    assert!(!fixture.path("other.env").exists());

    // Launched applications get URIs, their directory and the session environment
    launch(
        &connection,
        PROBE_ID,
        &["file:///tmp/a%20b", "https://example.org/"],
    )
    .await
    .unwrap();
    let launched = fixture.env_of("launched.env").await;
    assert_eq!(launched["WAYLAND_DISPLAY"], "wayland-test");
    assert!(!launched.contains_key("WAYLAND_SOCKET"));
    assert!(!launched.contains_key("DISPLAY"));
    assert_eq!(
        fs::read_to_string(fixture.path("launched.args")).unwrap(),
        "file:///tmp/a%20b\nhttps://example.org/\n"
    );
    assert_eq!(
        fs::read_to_string(fixture.path("launched.pwd"))
            .unwrap()
            .trim(),
        fixture.path("work").to_string_lossy()
    );

    launch_action(&connection, PROBE_ID, "second")
        .await
        .unwrap();
    fixture.env_of("action.env").await;

    assert_eq!(
        launch(&connection, "org.example.Missing", &[]).await,
        Err("io.liri.Fluo.Launcher.Error.NotFound".into())
    );
    assert_eq!(
        launch_action(&connection, PROBE_ID, "missing").await,
        Err("io.liri.Fluo.Launcher.Error.NotFound".into())
    );

    // D-Bus activation sees the session too
    let activation = activation_env(&fixture, &connection).await;
    assert_eq!(activation["WAYLAND_DISPLAY"], "wayland-test");
    assert_eq!(activation["XDG_CURRENT_DESKTOP"], "Fluo");

    assert!(fixture.logout().await.success());
    assert!(wait_for_exit(&mut session).await.success());

    // Applications go before the compositor, so they can still save
    let log = fixture.log();
    let compositor = log
        .iter()
        .position(|line| line == "compositor-stopped")
        .unwrap();
    for app in ["launched-stopped", "action-stopped", "autostart-stopped"] {
        let position = log.iter().position(|line| line == app);
        assert!(position.is_some_and(|p| p < compositor), "{app} in {log:?}");
    }
}

#[tokio::test]
async fn sigterm_logs_out() {
    let Some(fixture) = Fixture::new() else {
        return;
    };
    let connection = fixture.bus.connect().await;
    let mut session = fixture.session(&["--no-systemd"]);
    wait_for_name(&connection, MANAGER).await;
    fixture.env_of("autostart.env").await;

    let pid = rustix::process::Pid::from_raw(session.id().unwrap() as i32).unwrap();
    rustix::process::kill_process(pid, rustix::process::Signal::TERM).unwrap();

    assert!(wait_for_exit(&mut session).await.success());
    let log = fixture.log();
    assert!(log.contains(&"autostart-stopped".to_owned()), "{log:?}");
    assert!(log.contains(&"compositor-stopped".to_owned()), "{log:?}");
}

#[tokio::test]
async fn publishes_displays_the_compositor_adds_later() {
    let Some(mut fixture) = Fixture::new() else {
        return;
    };
    fixture.env.insert("FLUO_TEST_DISPLAY".into(), ":9".into());
    let connection = fixture.bus.connect().await;
    let mut session = fixture.session(&["--no-systemd"]);
    wait_for_name(&connection, MANAGER).await;

    // Until the compositor tells, there is no display for X11 clients
    let mut display = activation_env(&fixture, &connection)
        .await
        .remove("DISPLAY");
    assert_eq!(display.as_deref(), Some(""));
    for _ in 0..40 {
        if display.as_deref() == Some(":9") {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
        display = activation_env(&fixture, &connection)
            .await
            .remove("DISPLAY");
    }
    assert_eq!(display.as_deref(), Some(":9"));

    assert!(fixture.logout().await.success());
    wait_for_exit(&mut session).await;
}

#[tokio::test]
async fn fails_when_the_compositor_exits_early() {
    let Some(mut fixture) = Fixture::new() else {
        return;
    };
    fixture
        .env
        .insert("FLUO_TEST_COMPOSITOR".into(), "exit".into());
    let mut session = fixture.session(&["--no-systemd"]);
    assert!(!wait_for_exit(&mut session).await.success());
}

#[tokio::test]
async fn fails_when_the_compositor_never_gets_ready() {
    let Some(mut fixture) = Fixture::new() else {
        return;
    };
    // Closes the pipe without a word, then exits cleanly
    fixture
        .env
        .insert("FLUO_TEST_COMPOSITOR".into(), "close".into());
    let mut session = fixture.session(&["--no-systemd"]);
    assert!(!wait_for_exit(&mut session).await.success());
    assert!(!fixture.path("autostart.env").exists());
}

#[tokio::test]
async fn a_second_session_on_the_same_bus_refuses_to_start() {
    let Some(fixture) = Fixture::new() else {
        return;
    };
    let connection = fixture.bus.connect().await;
    let mut first = fixture.session(&["--no-systemd"]);
    wait_for_name(&connection, MANAGER).await;

    let mut second = fixture.session(&["--no-systemd"]);
    assert!(!wait_for_exit(&mut second).await.success());

    assert!(fixture.logout().await.success());
    assert!(wait_for_exit(&mut first).await.success());
}

#[tokio::test]
async fn logout_without_a_session_does_nothing() {
    let Some(fixture) = Fixture::new() else {
        return;
    };
    assert!(fixture.logout().await.success());
}

#[tokio::test]
async fn nested_sessions_leave_the_host_login_session_alone() {
    let Some(mut fixture) = Fixture::new() else {
        return;
    };
    // Inside another desktop, on the bus that dbus-run-session would have started
    fixture.env.extend([
        ("WAYLAND_DISPLAY".to_owned(), "wayland-host".to_owned()),
        ("DISPLAY".to_owned(), ":0".to_owned()),
        ("XDG_SESSION_ID".to_owned(), "7".to_owned()),
        ("XDG_SEAT".to_owned(), "seat0".to_owned()),
        ("FLUO_SESSION_BUS".to_owned(), "1".to_owned()),
    ]);
    let connection = fixture.bus.connect().await;
    let mut session = fixture.session(&[]);
    wait_for_name(&connection, MANAGER).await;

    // The compositor connects to the host display, its clients to the compositor
    let compositor = fixture.env_of("compositor.env").await;
    assert_eq!(compositor["WAYLAND_DISPLAY"], "wayland-host");
    let autostart = fixture.env_of("autostart.env").await;
    assert_eq!(autostart["WAYLAND_DISPLAY"], "wayland-test");
    for env in [&compositor, &autostart] {
        for name in ["XDG_SESSION_ID", "XDG_SEAT", "FLUO_SESSION_BUS"] {
            assert!(!env.contains_key(name), "{name}");
        }
    }
    assert!(!autostart.contains_key("DISPLAY"));

    assert!(fixture.logout().await.success());
    assert!(wait_for_exit(&mut session).await.success());
}
