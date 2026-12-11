// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! The locale from the settings, which falls back to the system locale.

mod common;

use std::path::Path;

use common::*;
use settei::schema::{COMPILED_FILE_NAME, CompiledSchemas};
use zbus::interface;

struct Locale1;

#[interface(name = "org.freedesktop.locale1")]
impl Locale1 {
    #[zbus(property)]
    fn locale(&self) -> Vec<String> {
        vec!["LANG=it_IT.UTF-8".into()]
    }
}

#[tokio::test]
async fn empty_settings_mean_the_system_locale() {
    let Some(mut fixture) = Fixture::new() else {
        return;
    };
    // The schema as installed, compiled where the session looks for it
    let schemas = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/settings");
    let compiled = CompiledSchemas::compile_dir(schemas, true).unwrap();
    std::fs::create_dir_all(fixture.path("schemas")).unwrap();
    std::fs::write(
        fixture.path("schemas").join(COMPILED_FILE_NAME),
        compiled.to_bytes().unwrap(),
    )
    .unwrap();

    let localed = mock_connection(&fixture.system).await;
    localed
        .object_server()
        .at("/org/freedesktop/locale1", Locale1)
        .await
        .unwrap();
    localed
        .request_name("org.freedesktop.locale1")
        .await
        .unwrap();

    fixture.env.insert("LANG".into(), "C.UTF-8".into());
    let connection = fixture.bus.connect().await;
    let mut session = fixture.session(&["--no-systemd"]);
    wait_for_name(&connection, MANAGER).await;

    for env in [
        fixture.env_of("compositor.env").await,
        fixture.env_of("autostart.env").await,
    ] {
        assert_eq!(env["LANG"], "it_IT.UTF-8");
        assert_eq!(env["LC_MESSAGES"], "it_IT.UTF-8");
        assert_eq!(env["LANGUAGE"], "it_IT");
        assert_eq!(env["LC_TIME"], "it_IT.UTF-8");
        assert_eq!(env["LC_MEASUREMENT"], "it_IT.UTF-8");
    }

    assert!(fixture.logout().await.success());
    assert!(wait_for_exit(&mut session).await.success());
}

#[tokio::test]
async fn without_settings_the_locale_stays() {
    let Some(mut fixture) = Fixture::new() else {
        return;
    };
    fixture.env.insert("LANG".into(), "C.UTF-8".into());
    let connection = fixture.bus.connect().await;
    let mut session = fixture.session(&["--no-systemd"]);
    wait_for_name(&connection, MANAGER).await;

    let env = fixture.env_of("autostart.env").await;
    assert_eq!(env["LANG"], "C.UTF-8");
    assert!(!env.contains_key("LC_TIME"));

    assert!(fixture.logout().await.success());
    assert!(wait_for_exit(&mut session).await.success());
}
