// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! The login screen that greetd runs, with `--greeter`.

mod common;

use std::fs;

use common::*;
use zbus::{fdo::DBusProxy, names::BusName};

#[tokio::test]
async fn runs_only_the_compositor() {
    let Some(mut fixture) = Fixture::new() else {
        return;
    };
    // As greetd may run it, without a session bus
    fixture.env.remove("DBUS_SESSION_BUS_ADDRESS");
    let sessions = fixture.path("share/wayland-sessions");
    fs::create_dir_all(&sessions).unwrap();
    fs::write(
        sessions.join("other.desktop"),
        "[Desktop Entry]\nName=Other\nExec=other-session\n",
    )
    .unwrap();
    fixture.env.insert(
        "XDG_DATA_DIRS".into(),
        fixture.path("share").display().to_string(),
    );
    let connection = fixture.bus.connect().await;
    let mut greeter = fixture.session(&["--greeter", "--", "--backend=tty"]);
    wait_for_file(&fixture.path("compositor.trapped")).await;

    assert_eq!(
        fs::read_to_string(fixture.path("compositor.args")).unwrap(),
        "--greeter\n--backend=tty\n"
    );
    let env = fixture.env_of("compositor.env").await;
    assert_eq!(
        env["FLUO_GREETER_SESSION"],
        env!("CARGO_BIN_EXE_fluo-session")
    );
    assert_eq!(env["QT_QPA_PLATFORM"], "wayland");
    let offered = &env["FLUO_GREETER_SESSIONS"];
    for part in [env!("CARGO_BIN_EXE_fluo-session"), "other-session"] {
        assert!(offered.contains(part), "{offered}");
    }
    assert!(!env.contains_key("DBUS_SESSION_BUS_ADDRESS"));

    let dbus = DBusProxy::new(&connection).await.unwrap();
    for name in [MANAGER, LAUNCHER] {
        let name = BusName::try_from(name).unwrap();
        assert!(!dbus.name_has_owner(name).await.unwrap());
    }
    assert!(!fixture.path("autostart.env").exists());

    // greetd ends a greeter with SIGTERM
    let pid = rustix::process::Pid::from_raw(greeter.id().unwrap() as i32).unwrap();
    rustix::process::kill_process(pid, rustix::process::Signal::TERM).unwrap();
    assert!(wait_for_exit(&mut greeter).await.success());
    assert_eq!(fixture.log(), ["compositor-stopped"]);
}

#[tokio::test]
async fn ends_with_the_status_of_the_compositor() {
    let Some(mut fixture) = Fixture::new() else {
        return;
    };
    // A value already set stays
    fixture
        .env
        .insert("FLUO_GREETER_SESSION".into(), "other-session".into());
    for (behaviour, status) in [("close", 0), ("exit", 3)] {
        fixture
            .env
            .insert("FLUO_TEST_COMPOSITOR".into(), behaviour.into());
        let mut greeter = fixture.session(&["--greeter"]);
        assert_eq!(wait_for_exit(&mut greeter).await.code(), Some(status));
    }
    let env = fixture.env_of("compositor.env").await;
    assert_eq!(env["FLUO_GREETER_SESSION"], "other-session");
}
