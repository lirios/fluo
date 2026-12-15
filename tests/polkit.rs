// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! What QML sees of `Fluo.Services.Polkit`, against a mock polkit on a private
//! bus that stands in for the system bus.

mod common;

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use fluo_qml_tests::Qml;
use zbus::{interface, object_server::SignalEmitter};
use zbus_polkit::policykit1::{AuthorizationResult, Subject};

const PATH: &str = "/org/freedesktop/PolicyKit1/Authority";

/// What the mock does, and what it was asked
#[derive(Default)]
struct State {
    authorized: bool,
    /// Whether the user logs in when asked, or there is no agent
    agent: bool,
    /// The flags of each check
    checks: Vec<u32>,
}

#[derive(Clone, Default)]
struct Mock(Arc<Mutex<State>>);

struct Authority(Mock);

#[interface(name = "org.freedesktop.PolicyKit1.Authority")]
impl Authority {
    fn check_authorization(
        &self,
        _subject: Subject,
        action_id: String,
        _details: HashMap<String, String>,
        flags: u32,
        _cancellation_id: String,
    ) -> AuthorizationResult {
        let mut state = (self.0).0.lock().unwrap();
        state.checks.push(flags);
        // This action is allowed to everyone
        if action_id == "org.fluo.open" {
            return AuthorizationResult {
                is_authorized: true,
                is_challenge: false,
                details: HashMap::new(),
            };
        }
        if !state.authorized && flags & 1 != 0 && state.agent {
            state.authorized = true;
        }
        AuthorizationResult {
            is_authorized: state.authorized,
            is_challenge: !state.authorized,
            details: HashMap::new(),
        }
    }

    #[zbus(signal)]
    async fn changed(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;
}

const MEMBERS: &str = r#"
    readonly property var action: AuthorizedAction { actionId: "org.fluo.lock" }
    readonly property var open: AuthorizedAction { actionId: "org.fluo.open" }
"#;

fn main() {
    let Some(setup) = common::setup() else {
        return;
    };

    // The mock answers from these threads while this one runs Qt
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();
    let mock = Mock::default();
    let daemon = runtime.block_on(async {
        let daemon = setup.bus.connect().await;
        daemon
            .object_server()
            .at(PATH, Authority(mock.clone()))
            .await
            .unwrap();
        daemon
            .request_name("org.freedesktop.PolicyKit1")
            .await
            .unwrap();
        daemon
    });

    let mut qml = Qml::load(&setup.modules, "Fluo.Services.Polkit", MEMBERS);

    // It exposes the properties, and is locked until asked
    assert_eq!(
        qml.eval(
            "['actionId', 'authorized', 'busy', 'errorMessage']
                 .filter(name => action[name] === undefined).join()"
        ),
        ""
    );
    qml.wait_for("action.actionId", "org.fluo.lock");
    qml.wait_until("the first check", || {
        mock.0.lock().unwrap().checks.contains(&0)
    });
    assert_eq!(qml.eval("action.authorized"), "false");

    // It reports that nothing can ask for the password
    qml.eval("action.authorize()");
    qml.wait_for("action.errorMessage.includes('agent')", "true");
    qml.wait_for("action.busy", "false");
    assert_eq!(qml.eval("action.authorized"), "false");

    // It opens when the user logs in, and forgets the error
    mock.0.lock().unwrap().agent = true;
    qml.eval("action.authorize()");
    qml.wait_for("action.authorized", "true");
    assert_eq!(qml.eval("action.errorMessage"), "");

    // It closes when polkit says that the authorization is gone
    mock.0.lock().unwrap().authorized = false;
    mock.0.lock().unwrap().agent = false;
    runtime.block_on(async {
        let emitter = SignalEmitter::new(&daemon, PATH).unwrap();
        Authority::changed(&emitter).await.unwrap();
    });
    qml.wait_for("action.authorized", "false");

    // An action that is authorized already is open without asking
    qml.wait_for("open.authorized", "true");
}
