// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! What QML sees of `Fluo.Dialogs`, asked as the portal asks it, on a private
//! bus. The service itself is tested in `fluo-dialogs`.

mod common;

use fluo_dialogs::{
    AccessRequest, AppChooserRequest, Choice, DENIED, DialogsProxy, ENDED, GRANTED,
    LauncherRequest, PORTAL_NAME,
};
use fluo_qml_tests::Qml;
use tokio::{runtime::Runtime, task::JoinHandle};

const MEMBERS: &str = r#"
    readonly property var dialogs: Dialogs
    property int ticket
    property int closed
    property string asked

    readonly property Connections connections: Connections {
        target: root.dialogs

        function onAccessRequested(number, appId, kind, subject, image, title,
                                   subtitle, body, denyLabel, grantLabel, icon, choices) {
            root.asked = JSON.stringify([appId, kind, subject, image, title, subtitle,
                                         body, denyLabel, grantLabel, icon, choices]);
            root.ticket = number;
        }
        function onAppChooserRequested(number, appId, choices, lastChoice, uri, filename) {
            root.asked = JSON.stringify([appId, choices, lastChoice, uri, filename]);
            root.ticket = number;
        }
        function onLauncherRequested(number, appId, name, icon, address, editableName) {
            root.asked = JSON.stringify([appId, name, icon, address, editableName]);
            root.ticket = number;
        }
        function onChoicesChanged(number, choices) {
            root.asked = JSON.stringify(choices);
        }
        function onRequestClosed(number) { root.closed = number; }
    }
"#;

fn choice(id: &str, label: &str, options: &[(&str, &str)], selected: &str) -> Choice {
    Choice {
        id: id.into(),
        label: label.into(),
        options: options
            .iter()
            .map(|&(id, label)| (id.into(), label.into()))
            .collect(),
        selected: selected.into(),
    }
}

/// Waits for the answer to a call, which the user interface has to give
fn answer<T>(qml: &mut Qml, runtime: &Runtime, call: JoinHandle<zbus::Result<T>>) -> T {
    qml.wait_until("the answer", || call.is_finished());
    runtime.block_on(call).unwrap().unwrap()
}

fn main() {
    let Some(setup) = common::setup() else {
        return;
    };
    // The shell only takes calls from the portal's program, which this one
    // stands in for
    // Safety: there is no other thread yet
    unsafe { std::env::set_var("FLUO_PORTAL_PATH", std::env::current_exe().unwrap()) };

    // The calls wait on these threads while this one runs Qt
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();
    let portal = runtime.block_on(async {
        let portal = setup.bus.connect().await;
        portal.request_name(PORTAL_NAME).await.unwrap();
        portal
    });
    let dialogs = runtime.block_on(DialogsProxy::new(&portal)).unwrap();
    let ask = |id: u32| {
        let dialogs = dialogs.clone();
        runtime.spawn(async move {
            let request = AccessRequest {
                app_id: "org.example.App".into(),
                kind: "account".into(),
                subject: "Ann".into(),
                image: "file:///ann.png".into(),
                title: "Use the camera?".into(),
                subtitle: "Subtitle".into(),
                body: "Body".into(),
                deny_label: "No".into(),
                grant_label: "Yes".into(),
                icon: "camera-web-symbolic".into(),
                choices: vec![
                    choice(
                        "camera",
                        "Camera",
                        &[("front", "Front"), ("back", "Back")],
                        "back",
                    ),
                    choice("remember", "Remember", &[], ""),
                ],
            };
            dialogs.access_dialog(id, &request).await
        })
    };

    let mut qml = Qml::load(&setup.modules, "Fluo.Dialogs", MEMBERS);
    qml.wait_for("dialogs.available", "true");

    // It passes the question to QML, and the answer back
    let pending = ask(1);
    qml.wait_for("ticket !== 0", "true");
    assert_eq!(
        qml.eval("asked"),
        concat!(
            r#"["org.example.App","account","Ann","file:///ann.png","Use the camera?","Subtitle","Body","No","Yes","#,
            r#""camera-web-symbolic",["#,
            r#"{"id":"camera","label":"Camera","options":[{"id":"front","label":"Front"},"#,
            r#"{"id":"back","label":"Back"}],"selected":"back"},"#,
            r#"{"id":"remember","label":"Remember","options":[],"selected":"false"}]]"#,
        )
    );
    qml.eval("dialogs.grant(ticket, ['front', 'true'])");
    let selected = vec![
        ("camera".to_owned(), "front".to_owned()),
        ("remember".to_owned(), "true".to_owned()),
    ];
    assert_eq!(answer(&mut qml, &runtime, pending), (GRANTED, selected));

    // It passes the applications to QML, and the choice back
    let previous = qml.eval("ticket");
    let choose = dialogs.clone();
    let pending = runtime.spawn(async move {
        let request = AppChooserRequest {
            app_id: "org.example.App".into(),
            choices: vec!["one".into(), "two".into()],
            last_choice: "two".into(),
            uri: "https://example.org/".into(),
            filename: "page.html".into(),
        };
        choose.choose_application(10, &request).await
    });
    qml.wait_for(&format!("ticket !== {previous}"), "true");
    assert_eq!(
        qml.eval("asked"),
        r#"["org.example.App",["one","two"],"two","https://example.org/","page.html"]"#
    );
    runtime
        .block_on(dialogs.update_choices(10, &["two".into(), "three".into()]))
        .unwrap();
    qml.wait_for("asked", r#"["two","three"]"#);
    qml.eval("dialogs.choose(ticket, 'three')");
    assert_eq!(
        answer(&mut qml, &runtime, pending),
        (GRANTED, "three".to_owned())
    );

    // It passes a launcher to QML, and its name back
    let previous = qml.eval("ticket");
    let install = dialogs.clone();
    let pending = runtime.spawn(async move {
        let request = LauncherRequest {
            app_id: "org.example.App".into(),
            name: "Mail".into(),
            icon: "file:///icon.png".into(),
            address: "https://mail.example.org/".into(),
            editable_name: true,
        };
        install.install_launcher(11, &request).await
    });
    qml.wait_for(&format!("ticket !== {previous}"), "true");
    assert_eq!(
        qml.eval("asked"),
        r#"["org.example.App","Mail","file:///icon.png","https://mail.example.org/",true]"#
    );
    qml.eval("dialogs.choose(ticket, 'Post')");
    assert_eq!(
        answer(&mut qml, &runtime, pending),
        (GRANTED, "Post".to_owned())
    );

    // It denies
    let previous = qml.eval("ticket");
    let pending = ask(2);
    qml.wait_for(&format!("ticket !== {previous}"), "true");
    qml.eval("dialogs.deny(ticket)");
    assert_eq!(answer(&mut qml, &runtime, pending).0, DENIED);

    // and it closes
    let previous = qml.eval("ticket");
    let pending = ask(3);
    qml.wait_for(&format!("ticket !== {previous}"), "true");
    runtime.block_on(dialogs.close(3)).unwrap();
    assert_eq!(answer(&mut qml, &runtime, pending).0, ENDED);
    qml.wait_for("closed === ticket", "true");
}
