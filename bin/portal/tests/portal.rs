// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! The portal on a private bus, with mock notification server, launcher,
//! logind and applications.

mod common;

use std::{
    collections::HashMap,
    fs,
    io::Write,
    sync::{Arc, Mutex},
    time::Duration,
};

use common::*;
use fluo_dialogs::{AccessRequest, AppChooserRequest, Event, LauncherRequest, Service};
use futures_util::StreamExt;
use zbus::{
    Connection, Proxy, fdo, interface,
    message::Message,
    object_server::SignalEmitter,
    zvariant::{Fd, ObjectPath, OwnedObjectPath, OwnedValue, Structure, Value},
};

const ACCESS: &str = "org.freedesktop.impl.portal.Access";
const ACCOUNT: &str = "org.freedesktop.impl.portal.Account";
const APP_CHOOSER: &str = "org.freedesktop.impl.portal.AppChooser";
const BACKGROUND: &str = "org.freedesktop.impl.portal.Background";
const DYNAMIC_LAUNCHER: &str = "org.freedesktop.impl.portal.DynamicLauncher";
const EMAIL: &str = "org.freedesktop.impl.portal.Email";
const INHIBIT: &str = "org.freedesktop.impl.portal.Inhibit";
const LOCKDOWN: &str = "org.freedesktop.impl.portal.Lockdown";
const NOTIFICATION: &str = "org.freedesktop.impl.portal.Notification";
const SETTINGS: &str = "org.freedesktop.impl.portal.Settings";
const USB: &str = "org.freedesktop.impl.portal.Usb";
const WALLPAPER: &str = "org.freedesktop.impl.portal.Wallpaper";

const APP: &str = "org.example.App";

type Options = HashMap<String, OwnedValue>;

fn handle(token: &str) -> ObjectPath<'static> {
    ObjectPath::try_from(format!(
        "/org/freedesktop/portal/desktop/request/1_1/{token}"
    ))
    .unwrap()
}

/// Serves `iface` at `path` and takes `name`, on a connection of its own
async fn serve<I: zbus::object_server::Interface>(
    fixture: &Fixture,
    name: &str,
    path: &str,
    iface: I,
) -> Connection {
    let connection = fixture.connect().await;
    connection.object_server().at(path, iface).await.unwrap();
    connection.request_name(name).await.unwrap();
    connection
}

async fn next_signal(stream: &mut zbus::proxy::SignalStream<'_>) -> Message {
    tokio::time::timeout(Duration::from_secs(5), stream.next())
        .await
        .expect("no signal came")
        .unwrap()
}

/// Waits until `check` holds
async fn eventually(mut check: impl FnMut() -> bool) {
    for _ in 0..250 {
        if check() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("it never happened");
}

#[tokio::test]
async fn exports_only_the_interfaces_it_implements() {
    let Some(mut fixture) = Fixture::new() else {
        return;
    };
    fixture.start(&[]).await;
    let connection = fixture.connect().await;
    let xml = fdo::IntrospectableProxy::builder(&connection)
        .destination(NAME)
        .unwrap()
        .path(PATH)
        .unwrap()
        .build()
        .await
        .unwrap()
        .introspect()
        .await
        .unwrap();
    for iface in [
        ACCESS,
        ACCOUNT,
        APP_CHOOSER,
        BACKGROUND,
        DYNAMIC_LAUNCHER,
        EMAIL,
        INHIBIT,
        LOCKDOWN,
        NOTIFICATION,
        SETTINGS,
        USB,
        WALLPAPER,
    ] {
        assert!(xml.contains(&format!("\"{iface}\"")), "{iface} is missing");
    }
    for iface in ["FileChooser", "Print", "Screenshot"] {
        assert!(!xml.contains(iface), "{iface} is exported");
    }

    let notification = Proxy::new(&connection, NAME, PATH, NOTIFICATION)
        .await
        .unwrap();
    assert_eq!(
        notification.get_property::<u32>("version").await.unwrap(),
        2
    );
    let settings = Proxy::new(&connection, NAME, PATH, SETTINGS).await.unwrap();
    assert_eq!(settings.get_property::<u32>("version").await.unwrap(), 1);
}

#[tokio::test]
async fn reads_settings_and_sets_wallpapers() {
    let Some(mut fixture) = Fixture::new() else {
        return;
    };
    fixture.start(&[]).await;
    let connection = fixture.connect().await;

    let all: HashMap<String, Options> =
        call(&connection, SETTINGS, "ReadAll", &(vec!["io.liri.fluo.*"],))
            .await
            .unwrap();
    assert!(all.contains_key("io.liri.fluo.shelf"));
    assert_eq!(
        *all["io.liri.fluo.background"]["mode"],
        Value::from("wallpaper")
    );
    let everything: HashMap<String, Options> =
        call(&connection, SETTINGS, "ReadAll", &(Vec::<String>::new(),))
            .await
            .unwrap();
    assert_eq!(everything.len(), all.len());
    let location: OwnedValue = call(
        &connection,
        SETTINGS,
        "Read",
        &("io.liri.fluo.shelf", "location"),
    )
    .await
    .unwrap();
    assert_eq!(*location, Value::from("bottom"));
    for (namespace, key) in [
        ("org.gnome.desktop.interface", "color-scheme"),
        ("io.liri.fluo.background", "missing"),
    ] {
        let error = call::<_, OwnedValue>(&connection, SETTINGS, "Read", &(namespace, key))
            .await
            .unwrap_err();
        assert_eq!(
            error_name(&error).as_deref(),
            Some("org.freedesktop.portal.Error.NotFound")
        );
    }

    let settings = Proxy::new(&connection, NAME, PATH, SETTINGS).await.unwrap();
    let mut changes = settings.receive_signal("SettingChanged").await.unwrap();
    let uri = "file:///home/user/Pictures/sea.jpg";
    let with_preview = HashMap::from([("show-preview", Value::from(true))]);
    let response: u32 = call(
        &connection,
        WALLPAPER,
        "SetWallpaperURI",
        &(handle("w1"), APP, "", uri, with_preview),
    )
    .await
    .unwrap();
    assert_eq!(response, 2);
    let picture: OwnedValue = call(
        &connection,
        SETTINGS,
        "Read",
        &("io.liri.fluo.background", "picture-url"),
    )
    .await
    .unwrap();
    assert_eq!(*picture, Value::from(""));

    let options = HashMap::from([("set-on", Value::from("lockscreen"))]);
    let response: u32 = call(
        &connection,
        WALLPAPER,
        "SetWallpaperURI",
        &(handle("w2"), APP, "", uri, options),
    )
    .await
    .unwrap();
    assert_eq!(response, 0);
    let picture: OwnedValue = call(
        &connection,
        SETTINGS,
        "Read",
        &("io.liri.fluo.background", "picture-url"),
    )
    .await
    .unwrap();
    assert_eq!(*picture, Value::from(uri));
    let change = next_signal(&mut changes).await;
    let (namespace, key, value): (String, String, OwnedValue) =
        change.body().deserialize().unwrap();
    assert_eq!(
        (namespace.as_str(), key.as_str()),
        ("io.liri.fluo.background", "picture-url")
    );
    assert_eq!(*value, Value::from(uri));
}

#[derive(Debug)]
struct Notify {
    app_name: String,
    replaces_id: u32,
    summary: String,
    body: String,
    actions: Vec<String>,
    hints: Options,
}

#[derive(Clone, Default)]
struct Server {
    notified: Arc<Mutex<Vec<Notify>>>,
    closed: Arc<Mutex<Vec<u32>>>,
}

#[interface(name = "org.freedesktop.Notifications")]
impl Server {
    fn get_capabilities(&self) -> Vec<String> {
        vec!["actions".into(), "body".into()]
    }

    #[allow(clippy::too_many_arguments)]
    fn notify(
        &self,
        app_name: String,
        replaces_id: u32,
        _app_icon: String,
        summary: String,
        body: String,
        actions: Vec<String>,
        hints: Options,
        _expire_timeout: i32,
    ) -> u32 {
        let mut notified = self.notified.lock().unwrap();
        notified.push(Notify {
            app_name,
            replaces_id,
            summary,
            body,
            actions,
            hints,
        });
        if replaces_id != 0 {
            replaces_id
        } else {
            100 + notified.len() as u32
        }
    }

    fn close_notification(&self, id: u32) {
        self.closed.lock().unwrap().push(id);
    }

    #[zbus(signal)]
    async fn action_invoked(
        emitter: &SignalEmitter<'_>,
        id: u32,
        action_key: &str,
    ) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn activation_token(
        emitter: &SignalEmitter<'_>,
        id: u32,
        activation_token: &str,
    ) -> zbus::Result<()>;
}

/// An application on the bus that records its activations
#[derive(Clone, Default)]
struct Application {
    calls: Arc<Mutex<Vec<String>>>,
}

fn text(value: &Value) -> String {
    match value {
        Value::Str(text) => text.to_string(),
        Value::Value(inner) => text(inner),
        other => format!("{other:?}"),
    }
}

fn token(platform_data: &Options) -> String {
    platform_data
        .get("activation-token")
        .map(|token| text(token))
        .unwrap_or_else(|| "-".into())
}

#[interface(name = "org.freedesktop.Application")]
impl Application {
    fn activate(&self, platform_data: Options) {
        let call = format!("Activate {}", token(&platform_data));
        self.calls.lock().unwrap().push(call);
    }

    fn activate_action(&self, action: String, parameter: Vec<OwnedValue>, platform_data: Options) {
        let parameter: Vec<String> = parameter.iter().map(|value| text(value)).collect();
        let call = format!(
            "ActivateAction {action} {} {}",
            parameter.join(","),
            token(&platform_data)
        );
        self.calls.lock().unwrap().push(call);
    }
}

fn button(
    label: &str,
    action: &str,
    target: Option<Value<'static>>,
) -> HashMap<String, Value<'static>> {
    let mut button = HashMap::from([
        ("label".to_owned(), Value::from(label.to_owned())),
        ("action".to_owned(), Value::from(action.to_owned())),
    ]);
    if let Some(target) = target {
        button.insert("target".to_owned(), target);
    }
    button
}

#[tokio::test]
async fn forwards_notifications_and_their_actions() {
    let Some(mut fixture) = Fixture::new() else {
        return;
    };
    let server = Server::default();
    let server_bus = serve(
        &fixture,
        "org.freedesktop.Notifications",
        "/org/freedesktop/Notifications",
        server.clone(),
    )
    .await;
    fixture.write(
        "share/applications/org.example.App.desktop",
        "[Desktop Entry]\nType=Application\nName=Example\nName[it]=Esempio\nExec=app\n",
    );
    fixture.start(&[]).await;
    let connection = fixture.connect().await;

    let icon_path = fixture.path("icon.png");
    let png = b"\x89PNG\r\n\x1a\nimage".to_vec();
    fs::write(&icon_path, &png).unwrap();
    let icon_file = fs::File::open(&icon_path).unwrap();
    let icon = Structure::from(("file-descriptor", Value::from(Fd::from(&icon_file))));
    let notification: HashMap<&str, Value> = HashMap::from([
        ("title", Value::from("Hello")),
        ("body", Value::from("World <b>")),
        ("priority", Value::from("urgent")),
        ("icon", Value::from(icon)),
        (
            "buttons",
            Value::from(vec![
                button("Open", "app.open", Some(Value::from("file"))),
                button("Later", "later", Some(Value::from("soon"))),
            ]),
        ),
    ]);
    call::<_, ()>(
        &connection,
        NOTIFICATION,
        "AddNotification",
        &(APP, "n1", notification),
    )
    .await
    .unwrap();

    let (server_id, image) = {
        let notified = server.notified.lock().unwrap();
        let notify = &notified[0];
        assert_eq!(notify.app_name, "Example");
        assert_eq!(notify.replaces_id, 0);
        assert_eq!(notify.summary, "Hello");
        assert_eq!(notify.body, "World <b>");
        assert_eq!(
            notify.actions,
            ["default", "", "button-0", "Open", "button-1", "Later"]
        );
        assert_eq!(*notify.hints["desktop-entry"], Value::from(APP));
        assert_eq!(*notify.hints["urgency"], Value::from(2u8));
        let Value::Str(image) = &*notify.hints["image-path"] else {
            panic!("no image-path");
        };
        (101, std::path::PathBuf::from(image.as_str()))
    };
    assert!(image.starts_with(fixture.path("run")));
    assert_eq!(image.extension().unwrap(), "png");
    assert_eq!(fs::read(&image).unwrap(), png);

    // The same ID updates the notification
    let update: HashMap<&str, Value> = HashMap::from([("title", Value::from("Hello again"))]);
    call::<_, ()>(
        &connection,
        NOTIFICATION,
        "AddNotification",
        &(APP, "n1", update),
    )
    .await
    .unwrap();
    assert_eq!(server.notified.lock().unwrap()[1].replaces_id, server_id);
    assert!(!image.exists());

    let update: HashMap<&str, Value> = HashMap::from([(
        "buttons",
        Value::from(vec![
            button("Open", "app.open", Some(Value::from("file"))),
            button("Later", "later", Some(Value::from("soon"))),
        ]),
    )]);
    call::<_, ()>(
        &connection,
        NOTIFICATION,
        "AddNotification",
        &(APP, "n1", update),
    )
    .await
    .unwrap();

    // Without the application on the bus, actions come back to the portal
    let portal = Proxy::new(&connection, NAME, PATH, NOTIFICATION)
        .await
        .unwrap();
    let mut invoked = portal.receive_signal("ActionInvoked").await.unwrap();
    let emitter = SignalEmitter::new(&server_bus, "/org/freedesktop/Notifications").unwrap();
    Server::action_invoked(&emitter, server_id, "button-1")
        .await
        .unwrap();
    let signal = next_signal(&mut invoked).await;
    let (app_id, id, action, parameter): (String, String, String, Vec<OwnedValue>) =
        signal.body().deserialize().unwrap();
    assert_eq!(
        (app_id.as_str(), id.as_str(), action.as_str()),
        (APP, "n1", "later")
    );
    assert_eq!(parameter.len(), 1);
    assert_eq!(*parameter[0], Value::from("soon"));
    Server::action_invoked(&emitter, server_id, "button-0")
        .await
        .unwrap();
    let signal = next_signal(&mut invoked).await;
    let (_, _, action, _): (String, String, String, Vec<OwnedValue>) =
        signal.body().deserialize().unwrap();
    assert_eq!(action, "app.open");

    // Exported actions go to the application itself
    let application = Application::default();
    let _app_bus = serve(&fixture, APP, "/org/example/App", application.clone()).await;
    Server::activation_token(&emitter, server_id, "token-1")
        .await
        .unwrap();
    Server::action_invoked(&emitter, server_id, "button-0")
        .await
        .unwrap();
    Server::action_invoked(&emitter, server_id, "default")
        .await
        .unwrap();
    eventually(|| application.calls.lock().unwrap().len() == 2).await;
    assert_eq!(
        *application.calls.lock().unwrap(),
        ["ActivateAction open file token-1", "Activate -"]
    );

    call::<_, ()>(
        &connection,
        NOTIFICATION,
        "RemoveNotification",
        &(APP, "n1"),
    )
    .await
    .unwrap();
    assert_eq!(*server.closed.lock().unwrap(), [server_id]);
}

#[derive(Debug, zbus::DBusError)]
#[zbus(prefix = "io.liri.Fluo.Launcher.Error")]
enum LauncherError {
    #[zbus(error)]
    ZBus(zbus::Error),
    NotFound(String),
}

#[derive(Clone, Default)]
struct Launcher {
    launched: Arc<Mutex<Vec<String>>>,
}

#[interface(name = "io.liri.Fluo.Launcher")]
impl Launcher {
    fn launch_application(&self, app_id: String, uris: Vec<String>) -> Result<(), LauncherError> {
        let call = format!("{app_id} {}", uris.join(","));
        self.launched.lock().unwrap().push(call);
        if app_id == "org.example.Hidden" {
            return Err(LauncherError::NotFound(format!(
                "there is no application {app_id}"
            )));
        }
        Ok(())
    }
}

#[tokio::test]
async fn opens_the_mail_client_through_the_launcher() {
    let Some(mut fixture) = Fixture::new() else {
        return;
    };
    let launcher = Launcher::default();
    let _launcher_bus = serve(
        &fixture,
        "io.liri.Fluo.Launcher",
        "/io/liri/Fluo/Launcher",
        launcher.clone(),
    )
    .await;
    let entry = "[Desktop Entry]\nType=Application\nName=Mail\nExec=mail %u\n";
    fixture.write("share/applications/org.example.Hidden.desktop", entry);
    fixture.write("share/applications/org.example.Mail.desktop", entry);
    fixture.write(
        "config/fluo-mimeapps.list",
        "[Default Applications]\n\
         x-scheme-handler/mailto=org.example.Missing.desktop;org.example.Hidden.desktop;org.example.Mail.desktop;\n",
    );
    fixture.start(&[]).await;
    let connection = fixture.connect().await;

    let options = HashMap::from([
        ("address", Value::from("ann@example.org")),
        ("subject", Value::from("Hi there")),
    ]);
    let (response, _): (u32, Options) = call(
        &connection,
        EMAIL,
        "ComposeEmail",
        &(handle("e1"), APP, "", &options),
    )
    .await
    .unwrap();
    assert_eq!(response, 0);
    assert_eq!(
        *launcher.launched.lock().unwrap(),
        [
            "org.example.Hidden mailto:ann@example.org?subject=Hi%20there",
            "org.example.Mail mailto:ann@example.org?subject=Hi%20there",
        ]
    );

    fs::remove_file(fixture.path("config/fluo-mimeapps.list")).unwrap();
    let (response, _): (u32, Options) = call(
        &connection,
        EMAIL,
        "ComposeEmail",
        &(handle("e2"), APP, "", &options),
    )
    .await
    .unwrap();
    assert_eq!(response, 2);
}

/// The calls it got, and the write ends of the pipes it handed out
#[derive(Clone, Default)]
struct Logind {
    calls: Arc<Mutex<Vec<String>>>,
    writers: Arc<Mutex<Vec<fs::File>>>,
}

#[interface(name = "org.freedesktop.login1.Manager")]
impl Logind {
    fn inhibit(
        &self,
        what: String,
        who: String,
        why: String,
        mode: String,
    ) -> zbus::zvariant::OwnedFd {
        self.calls
            .lock()
            .unwrap()
            .push(format!("{what} {who} {why} {mode}"));
        let (reader, writer) = std::io::pipe().unwrap();
        let writer = fs::File::from(std::os::fd::OwnedFd::from(writer));
        self.writers.lock().unwrap().push(writer);
        std::os::fd::OwnedFd::from(reader).into()
    }
}

// Writing fails once no one holds the read end
fn held(logind: &Logind, index: usize) -> bool {
    logind.writers.lock().unwrap()[index]
        .write_all(b"x")
        .is_ok()
}

#[tokio::test]
async fn inhibits_until_closed_or_the_caller_leaves() {
    let Some(mut fixture) = Fixture::new() else {
        return;
    };
    let logind = Logind::default();
    let _logind_bus = serve(
        &fixture,
        "org.freedesktop.login1",
        "/org/freedesktop/login1",
        logind.clone(),
    )
    .await;
    fixture.start(&[]).await;
    let connection = fixture.connect().await;

    let options = HashMap::from([("reason", Value::from("Playing a video"))]);
    call::<_, ()>(
        &connection,
        INHIBIT,
        "Inhibit",
        &(handle("i1"), APP, "", 4u32 | 8, &options),
    )
    .await
    .unwrap();
    // Sleep is held back without standing in the way of the user
    assert_eq!(
        *logind.calls.lock().unwrap(),
        [
            "idle org.example.App Playing a video block",
            "sleep org.example.App Playing a video block-weak"
        ]
    );
    assert!(held(&logind, 0));
    assert!(held(&logind, 1));
    connection
        .call_method(
            Some(NAME),
            handle("i1"),
            Some("org.freedesktop.impl.portal.Request"),
            "Close",
            &(),
        )
        .await
        .unwrap();
    assert!(!held(&logind, 0));
    assert!(!held(&logind, 1));
    let closed = connection
        .call_method(
            Some(NAME),
            handle("i1"),
            Some("org.freedesktop.impl.portal.Request"),
            "Close",
            &(),
        )
        .await;
    assert!(closed.is_err(), "the request is gone");

    // Logging out has no lock to take, and without fluo-session nothing to ask,
    // but the request still exists
    let none = HashMap::<&str, Value>::new();
    call::<_, ()>(
        &connection,
        INHIBIT,
        "Inhibit",
        &(handle("i2"), APP, "", 1u32, &none),
    )
    .await
    .unwrap();
    assert_eq!(logind.calls.lock().unwrap().len(), 2);
    connection
        .call_method(
            Some(NAME),
            handle("i2"),
            Some("org.freedesktop.impl.portal.Request"),
            "Close",
            &(),
        )
        .await
        .unwrap();

    let caller = fixture.connect().await;
    call::<_, ()>(
        &caller,
        INHIBIT,
        "Inhibit",
        &(handle("i3"), APP, "", 8u32, &none),
    )
    .await
    .unwrap();
    assert!(held(&logind, 2));
    drop(caller);
    eventually(|| !held(&logind, 2)).await;
}

#[tokio::test]
async fn holds_back_logging_out_through_the_session() {
    let Some(mut fixture) = Fixture::new() else {
        return;
    };
    let manager = SessionManager::default();
    let _session_bus = serve(
        &fixture,
        "io.liri.Fluo.SessionManager",
        "/io/liri/Fluo/SessionManager",
        manager.clone(),
    )
    .await;
    fixture.start(&[]).await;
    let connection = fixture.connect().await;

    let options = HashMap::from([("reason", Value::from("Unsaved work"))]);
    call::<_, ()>(
        &connection,
        INHIBIT,
        "Inhibit",
        &(handle("i1"), APP, "", 1u32 | 2, &options),
    )
    .await
    .unwrap();
    assert_eq!(manager.count("Inhibit org.example.App Unsaved work 3"), 1);
    connection
        .call_method(
            Some(NAME),
            handle("i1"),
            Some("org.freedesktop.impl.portal.Request"),
            "Close",
            &(),
        )
        .await
        .unwrap();
    assert_eq!(manager.count("Uninhibit 7"), 1);

    // A caller that leaves lets go too
    let caller = fixture.connect().await;
    call::<_, ()>(
        &caller,
        INHIBIT,
        "Inhibit",
        &(handle("i2"), APP, "", 1u32, &options),
    )
    .await
    .unwrap();
    drop(caller);
    eventually(|| manager.count("Uninhibit 7") == 2).await;
}

#[tokio::test]
async fn reports_application_states() {
    let Some(mut fixture) = Fixture::new() else {
        return;
    };
    fixture.start(&[]).await;
    let connection = fixture.connect().await;

    // There is no compositor
    let apps: Options = call(&connection, BACKGROUND, "GetAppState", &())
        .await
        .unwrap();
    assert!(apps.is_empty());
    let (response, results): (u32, Options) = call(
        &connection,
        BACKGROUND,
        "NotifyBackground",
        &(handle("b1"), APP, "Example"),
    )
    .await
    .unwrap();
    assert_eq!(response, 0);
    assert_eq!(*results["result"], Value::from(2u32));
}

#[tokio::test]
async fn keeps_what_is_locked_down() {
    let Some(mut fixture) = Fixture::new() else {
        return;
    };
    fixture.start(&[]).await;
    let connection = fixture.connect().await;
    let lockdown = Proxy::new(&connection, NAME, PATH, LOCKDOWN).await.unwrap();

    for name in [
        "disable-printing",
        "disable-save-to-disk",
        "disable-application-handlers",
        "disable-location",
        "disable-camera",
        "disable-microphone",
        "disable-sound-output",
    ] {
        assert!(
            !lockdown.get_property::<bool>(name).await.unwrap(),
            "{name}"
        );
    }

    let mut changes = lockdown
        .receive_property_changed::<bool>("disable-camera")
        .await;
    lockdown.set_property("disable-camera", true).await.unwrap();
    let change = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let change = changes.next().await.unwrap();
            if change.get().await.unwrap() {
                break;
            }
        }
    });
    change.await.expect("no change was announced");
    // It is a setting of Fluo's like any other
    let key = ("io.liri.fluo.lockdown", "disable-camera");
    let value: OwnedValue = call(&connection, SETTINGS, "Read", &key).await.unwrap();
    assert_eq!(*value, Value::from(true));
}

/// Calls AcquireDevices for a camera that can be written to, and a device
/// that says nothing about itself
fn acquire(connection: &Connection, token: &str) -> tokio::task::JoinHandle<Response> {
    let connection = connection.clone();
    let handle = handle(token);
    tokio::spawn(async move {
        let properties = HashMap::from([
            ("ID_VENDOR", Value::from("Example_Corp")),
            ("ID_MODEL", Value::from("cam")),
            ("ID_MODEL_FROM_DATABASE", Value::from("Camera 3000")),
        ]);
        let camera = HashMap::from([("properties", Value::from(properties))]);
        let writable = HashMap::from([("writable", Value::from(true))]);
        let devices = vec![
            ("cam", camera, writable),
            ("other", HashMap::new(), HashMap::new()),
        ];
        let body = (handle, "", APP, devices, Options::new());
        call(&connection, USB, "AcquireDevices", &body).await
    })
}

#[tokio::test]
async fn asks_which_usb_devices_to_hand_over() {
    let Some(mut fixture) = Fixture::new() else {
        return;
    };
    fixture.start(&[]).await;
    let connection = fixture.connect().await;
    let (service, events) = shell(&fixture).await;

    let pending = acquire(&connection, "some");
    let (ticket, request) = shown(&events).await;
    assert_eq!(request.kind, "usb");
    assert_eq!(request.app_id, APP);
    let choices: Vec<(&str, &str, &str)> = request
        .choices
        .iter()
        .map(|c| (c.id.as_str(), c.label.as_str(), c.selected.as_str()))
        .collect();
    assert_eq!(
        choices,
        [
            ("cam", "Example Corp Camera 3000", "true"),
            ("other", "other", "true")
        ]
    );
    service.grant(ticket, &["true".into(), "false".into()]);
    let (answer, results) = response(pending).await;
    assert_eq!(answer, 0);
    let devices: Vec<(String, Options)> =
        results["devices"].try_clone().unwrap().try_into().unwrap();
    assert_eq!(devices.len(), 1);
    assert_eq!(devices[0].0, "cam");
    assert_eq!(*devices[0].1["writable"], Value::from(true));

    // Allowing no device is refusing
    let pending = acquire(&connection, "nothing");
    let (ticket, _) = shown(&events).await;
    service.grant(ticket, &["false".into(), "false".into()]);
    let (answer, results) = response(pending).await;
    assert_eq!(answer, 1);
    assert!(results.is_empty());

    let pending = acquire(&connection, "denied");
    let (ticket, _) = shown(&events).await;
    service.deny(ticket);
    assert_eq!(response(pending).await.0, 1);
}

/// AccountsService, with one account
struct Accounts;

#[interface(name = "org.freedesktop.Accounts")]
impl Accounts {
    fn find_user_by_id(&self, _id: i64) -> OwnedObjectPath {
        ObjectPath::from_static_str_unchecked("/org/freedesktop/Accounts/User1").into()
    }
}

struct User {
    picture: String,
}

#[interface(name = "org.freedesktop.Accounts.User")]
impl User {
    #[zbus(property)]
    fn user_name(&self) -> String {
        "ann".into()
    }

    #[zbus(property)]
    fn real_name(&self) -> String {
        "Ann Lee".into()
    }

    #[zbus(property)]
    fn icon_file(&self) -> String {
        self.picture.clone()
    }
}

/// Calls GetUserInformation, which answers once the user did
fn information(connection: &Connection, token: &str) -> tokio::task::JoinHandle<Response> {
    let connection = connection.clone();
    let handle = handle(token);
    tokio::spawn(async move {
        let options = HashMap::from([("reason", Value::from("To sign your recipes."))]);
        let body = (handle, APP, "", options);
        call(&connection, ACCOUNT, "GetUserInformation", &body).await
    })
}

#[tokio::test]
async fn shares_the_user_details_when_allowed() {
    let Some(mut fixture) = Fixture::new() else {
        return;
    };
    let picture = fixture.path("ann lee.png");
    fs::write(&picture, b"png").unwrap();
    let accounts = serve(
        &fixture,
        "org.freedesktop.Accounts",
        "/org/freedesktop/Accounts",
        Accounts,
    )
    .await;
    let user = User {
        picture: picture.to_str().unwrap().to_owned(),
    };
    accounts
        .object_server()
        .at("/org/freedesktop/Accounts/User1", user)
        .await
        .unwrap();
    fixture.start(&[]).await;
    let connection = fixture.connect().await;
    let (service, events) = shell(&fixture).await;
    let uri = format!("file://{}", picture.to_str().unwrap().replace(' ', "%20"));

    let pending = information(&connection, "shared");
    let (ticket, request) = shown(&events).await;
    assert_eq!(request.kind, "account");
    assert_eq!(request.app_id, APP);
    assert_eq!(request.subject, "Ann Lee");
    assert_eq!(request.image, uri);
    assert_eq!(request.body, "To sign your recipes.");
    service.grant(ticket, &[]);
    let (answer, results) = response(pending).await;
    assert_eq!(answer, 0);
    assert_eq!(*results["id"], Value::from("ann"));
    assert_eq!(*results["name"], Value::from("Ann Lee"));
    assert_eq!(*results["image"], Value::from(uri.as_str()));

    let pending = information(&connection, "kept");
    let (ticket, _) = shown(&events).await;
    service.deny(ticket);
    let (answer, results) = response(pending).await;
    assert_eq!(answer, 1);
    assert!(results.is_empty());
}

/// Asks for a preview of `uri` as the wallpaper
fn preview(
    connection: &Connection,
    token: &str,
    uri: &'static str,
) -> tokio::task::JoinHandle<zbus::Result<u32>> {
    let connection = connection.clone();
    let handle = handle(token);
    tokio::spawn(async move {
        let options = HashMap::from([("show-preview", Value::from(true))]);
        let body = (handle, APP, "", uri, options);
        call(&connection, WALLPAPER, "SetWallpaperURI", &body).await
    })
}

async fn picture(connection: &Connection) -> OwnedValue {
    let key = ("io.liri.fluo.background", "picture-url");
    call(connection, SETTINGS, "Read", &key).await.unwrap()
}

#[tokio::test]
async fn sets_a_previewed_wallpaper_only_when_accepted() {
    let Some(mut fixture) = Fixture::new() else {
        return;
    };
    fixture.start(&[]).await;
    let connection = fixture.connect().await;
    let (service, events) = shell(&fixture).await;
    let uri = "file:///home/user/Pictures/sea.jpg";

    let pending = preview(&connection, "refused", uri);
    let (ticket, request) = shown(&events).await;
    assert_eq!(request.kind, "wallpaper");
    assert_eq!(request.app_id, APP);
    assert_eq!(request.image, uri);
    service.deny(ticket);
    assert_eq!(pending.await.unwrap().unwrap(), 1);
    assert_eq!(*picture(&connection).await, Value::from(""));

    // Nothing is fetched from the network to show it
    let pending = preview(&connection, "remote", "https://example.org/sea.jpg");
    assert_eq!(pending.await.unwrap().unwrap(), 2);
    assert!(events.is_empty());

    let pending = preview(&connection, "accepted", uri);
    let (ticket, _) = shown(&events).await;
    service.grant(ticket, &[]);
    assert_eq!(pending.await.unwrap().unwrap(), 0);
    assert_eq!(*picture(&connection).await, Value::from(uri));
}

/// Calls NotifyBackground, which answers once the user did
fn notify_background(connection: &Connection, token: &str) -> tokio::task::JoinHandle<Response> {
    let connection = connection.clone();
    let handle = handle(token);
    tokio::spawn(async move {
        let body = (handle, APP, "Example");
        call(&connection, BACKGROUND, "NotifyBackground", &body).await
    })
}

#[tokio::test]
async fn asks_before_an_application_runs_in_the_background() {
    let Some(mut fixture) = Fixture::new() else {
        return;
    };
    fixture.start(&[]).await;
    let connection = fixture.connect().await;
    let (service, events) = shell(&fixture).await;

    // Allow, don't allow, and dismissing the question
    for (token, choice, result) in [
        ("allow", Some("allow"), 1u32),
        ("forbid", Some("forbid"), 0),
        ("dismiss", None, 2),
    ] {
        let pending = notify_background(&connection, token);
        let (ticket, request) = shown(&events).await;
        assert_eq!(request.kind, "background");
        assert_eq!(request.subject, "Example");
        assert_eq!(request.choices[0].selected, "allow");
        match choice {
            Some(choice) => service.grant(ticket, &[choice.to_owned()]),
            None => service.deny(ticket),
        }
        let (answer, results) = response(pending).await;
        assert_eq!(answer, 0);
        assert_eq!(*results["result"], Value::from(result), "{token}");
    }
}

/// A serialized `GBytesIcon`
fn bytes_icon(bytes: &[u8]) -> Value<'static> {
    let inner = Value::from(bytes.to_vec());
    Value::from(Structure::from(("bytes", inner)))
}

/// Calls PrepareInstall, which answers once the user did
fn prepare_install(
    connection: &Connection,
    token: &str,
    options: HashMap<&'static str, Value<'static>>,
) -> tokio::task::JoinHandle<Response> {
    let connection = connection.clone();
    let handle = handle(token);
    tokio::spawn(async move {
        let icon = bytes_icon(b"\x89PNG\r\n\x1a\nimage");
        let body = (handle, APP, "", "Mail", icon, options);
        call(&connection, DYNAMIC_LAUNCHER, "PrepareInstall", &body).await
    })
}

async fn launcher_shown(events: &async_channel::Receiver<Event>) -> (u32, LauncherRequest) {
    match next_event(events).await {
        Event::Launcher { ticket, request } => (ticket, request),
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn asks_before_installing_a_launcher() {
    let Some(mut fixture) = Fixture::new() else {
        return;
    };
    fixture.start(&[]).await;
    let connection = fixture.connect().await;
    let (service, events) = shell(&fixture).await;

    let options = HashMap::from([
        ("launcher_type", Value::from(2u32)),
        ("target", Value::from("https://mail.example.org/")),
    ]);
    let pending = prepare_install(&connection, "installed", options);
    let (ticket, request) = launcher_shown(&events).await;
    assert_eq!(request.app_id, APP);
    assert_eq!(request.name, "Mail");
    assert_eq!(request.address, "https://mail.example.org/");
    assert!(request.editable_name);
    let icon = std::path::PathBuf::from(request.icon.strip_prefix("file://").unwrap());
    assert!(icon.starts_with(fixture.path("run")));
    assert_eq!(fs::read(&icon).unwrap(), b"\x89PNG\r\n\x1a\nimage");
    service.choose(ticket, "Post");
    let (answer, results) = response(pending).await;
    assert_eq!(answer, 0);
    assert_eq!(*results["name"], Value::from("Post"));
    // The serialized icon, in a variant of its own
    let Value::Value(returned) = &*results["icon"] else {
        panic!("{:?}", results["icon"]);
    };
    assert_eq!(**returned, bytes_icon(b"\x89PNG\r\n\x1a\nimage"));
    assert!(!icon.exists(), "the copy is gone with the dialog");

    let options = HashMap::from([("editable_name", Value::from(false))]);
    let pending = prepare_install(&connection, "refused", options);
    let (ticket, request) = launcher_shown(&events).await;
    assert!(!request.editable_name);
    assert_eq!(request.address, "");
    service.deny(ticket);
    let (answer, results) = response(pending).await;
    assert_eq!(answer, 1);
    assert!(results.is_empty());

    let body = (APP, Options::new());
    let token: u32 = call(&connection, DYNAMIC_LAUNCHER, "RequestInstallToken", &body)
        .await
        .unwrap();
    assert_eq!(token, 2);
}

/// The login session, which says whether the screen is locked
#[derive(Default)]
struct LoginSession {
    locked: bool,
}

#[interface(name = "org.freedesktop.login1.Session")]
impl LoginSession {
    #[zbus(property)]
    fn id(&self) -> String {
        "1".into()
    }

    #[zbus(property)]
    fn locked_hint(&self) -> bool {
        self.locked
    }
}

/// logind, as far as finding the session goes
struct Sessions;

#[interface(name = "org.freedesktop.login1.Manager")]
impl Sessions {
    fn get_session(&self, _id: &str) -> OwnedObjectPath {
        ObjectPath::from_static_str_unchecked("/org/freedesktop/login1/session/_1").into()
    }
}

/// The `screensaver-active` of the next state, which is for `session`
async fn state(states: &mut zbus::proxy::SignalStream<'_>, session: &ObjectPath<'_>) -> bool {
    let signal = next_signal(states).await;
    let (handle, state): (OwnedObjectPath, Options) = signal.body().deserialize().unwrap();
    assert_eq!(handle.as_str(), session.as_str());
    assert_eq!(*state["session-state"], Value::from(1u32));
    matches!(*state["screensaver-active"], Value::Bool(true))
}

/// fluo-session, as far as asking before it ends goes
#[derive(Clone, Default)]
struct SessionManager {
    calls: Arc<Mutex<Vec<String>>>,
}

impl SessionManager {
    fn count(&self, call: &str) -> usize {
        let calls = self.calls.lock().unwrap();
        calls.iter().filter(|made| *made == call).count()
    }
}

#[interface(name = "io.liri.Fluo.SessionManager")]
impl SessionManager {
    fn register_client(&self) {
        self.calls.lock().unwrap().push("RegisterClient".into());
    }

    fn query_end_response(&self) {
        self.calls.lock().unwrap().push("QueryEndResponse".into());
    }

    fn inhibit(&self, app_id: String, reason: String, flags: u32) -> u32 {
        let call = format!("Inhibit {app_id} {reason} {flags}");
        self.calls.lock().unwrap().push(call);
        7
    }

    fn uninhibit(&self, cookie: u32) {
        let call = format!("Uninhibit {cookie}");
        self.calls.lock().unwrap().push(call);
    }

    #[zbus(signal)]
    async fn session_state_changed(emitter: &SignalEmitter<'_>, state: u32) -> zbus::Result<()>;
}

/// The handle and `session-state` of the next state
async fn session_state(states: &mut zbus::proxy::SignalStream<'_>) -> (String, u32) {
    let signal = next_signal(states).await;
    let (handle, state): (OwnedObjectPath, Options) = signal.body().deserialize().unwrap();
    let session_state = u32::try_from(&state["session-state"]).unwrap();
    (handle.to_string(), session_state)
}

#[tokio::test]
async fn asks_monitors_before_the_session_ends() {
    let Some(mut fixture) = Fixture::new() else {
        return;
    };
    const SESSION: &str = "io.liri.Fluo.SessionManager";
    const SESSION_PATH: &str = "/io/liri/Fluo/SessionManager";
    let manager = SessionManager::default();
    let session_bus = serve(&fixture, SESSION, SESSION_PATH, manager.clone()).await;
    let emitter = SignalEmitter::new(&session_bus, SESSION_PATH).unwrap();
    fixture.start(&[]).await;
    let connection = fixture.connect().await;
    let inhibit = Proxy::new(&connection, NAME, PATH, INHIBIT).await.unwrap();
    let mut states = inhibit.receive_signal("StateChanged").await.unwrap();

    let caller = fixture.connect().await;
    let sessions = [handle("first"), handle("second"), handle("leaving")];
    for (i, session) in sessions.iter().enumerate() {
        let on = if i == 2 { &caller } else { &connection };
        let body = (handle(&format!("m{i}")), session, APP, "");
        let response: u32 = call(on, INHIBIT, "CreateMonitor", &body).await.unwrap();
        assert_eq!(response, 0);
        assert_eq!(session_state(&mut states).await.1, 1);
    }
    assert_eq!(manager.count("RegisterClient"), 1);

    SessionManager::session_state_changed(&emitter, 2)
        .await
        .unwrap();
    for _ in &sessions {
        assert_eq!(session_state(&mut states).await.1, 2);
    }

    // fluo-session gets its answer once no monitor owes one
    call::<_, ()>(&connection, INHIBIT, "QueryEndResponse", &(&sessions[0],))
        .await
        .unwrap();
    connection
        .call_method(
            Some(NAME),
            sessions[1].clone(),
            Some("org.freedesktop.impl.portal.Session"),
            "Close",
            &(),
        )
        .await
        .unwrap();
    assert_eq!(manager.count("QueryEndResponse"), 0);
    drop(caller);
    eventually(|| manager.count("QueryEndResponse") == 1).await;

    SessionManager::session_state_changed(&emitter, 3)
        .await
        .unwrap();
    assert_eq!(
        session_state(&mut states).await,
        (sessions[0].to_string(), 3)
    );

    // A new fluo-session is told about the backend again, and starts over
    drop((emitter, session_bus));
    let _session_bus = serve(&fixture, SESSION, SESSION_PATH, manager.clone()).await;
    eventually(|| manager.count("RegisterClient") == 2).await;
    let session = handle("after");
    let body = (handle("m3"), &session, APP, "");
    let response: u32 = call(&connection, INHIBIT, "CreateMonitor", &body)
        .await
        .unwrap();
    assert_eq!(response, 0);
    assert_eq!(session_state(&mut states).await, (session.to_string(), 1));
}

#[tokio::test]
async fn tells_monitors_when_the_screen_is_locked() {
    let Some(mut fixture) = Fixture::new() else {
        return;
    };
    let logind = serve(
        &fixture,
        "org.freedesktop.login1",
        "/org/freedesktop/login1",
        Sessions,
    )
    .await;
    let objects = logind.object_server();
    let auto = "/org/freedesktop/login1/session/auto";
    objects.at(auto, LoginSession::default()).await.unwrap();
    let path = "/org/freedesktop/login1/session/_1";
    objects.at(path, LoginSession::default()).await.unwrap();
    fixture.start(&[]).await;
    let connection = fixture.connect().await;
    let inhibit = Proxy::new(&connection, NAME, PATH, INHIBIT).await.unwrap();
    let mut states = inhibit.receive_signal("StateChanged").await.unwrap();

    let session = handle("monitor");
    let response: u32 = call(
        &connection,
        INHIBIT,
        "CreateMonitor",
        &(handle("m1"), &session, APP, ""),
    )
    .await
    .unwrap();
    assert_eq!(response, 0);
    assert!(!state(&mut states, &session).await);

    let login = objects.interface::<_, LoginSession>(path).await.unwrap();
    for locked in [true, false] {
        login.get_mut().await.locked = locked;
        login
            .get()
            .await
            .locked_hint_changed(login.signal_emitter())
            .await
            .unwrap();
        assert_eq!(state(&mut states, &session).await, locked);
    }

    let close = || {
        connection.call_method(
            Some(NAME),
            session.clone(),
            Some("org.freedesktop.impl.portal.Session"),
            "Close",
            &(),
        )
    };
    close().await.unwrap();
    assert!(close().await.is_err(), "the monitor is gone");
}

#[tokio::test]
async fn takes_the_user_from_the_password_database_without_accountsservice() {
    let Some(mut fixture) = Fixture::new() else {
        return;
    };
    fixture.start(&[]).await;
    let connection = fixture.connect().await;
    let (service, events) = shell(&fixture).await;

    let pending = information(&connection, "fallback");
    let (ticket, request) = shown(&events).await;
    assert!(!request.subject.is_empty());
    assert_eq!(request.image, "");
    service.grant(ticket, &[]);
    let (answer, results) = response(pending).await;
    assert_eq!(answer, 0);
    assert_eq!(*results["name"], Value::from(request.subject.as_str()));
}

#[tokio::test]
async fn replaces_a_running_backend_only_when_asked() {
    let Some(mut fixture) = Fixture::new() else {
        return;
    };
    fixture.start(&[]).await;
    let refused = fixture.command().status().unwrap();
    assert!(!refused.success());
    fixture.start(&["--replace"]).await;
    assert!(fixture.exit_status(0).await.success());
}

/// A shell that serves the dialogs, and what it was told
async fn shell(fixture: &Fixture) -> (Service, async_channel::Receiver<Event>) {
    let (sender, events) = async_channel::unbounded();
    // The only program it lets ask
    let portal = env!("CARGO_BIN_EXE_xdg-desktop-portal-fluo");
    let service = Service::start_on(fixture.builder(), portal, move |event| {
        let _ = sender.try_send(event);
    })
    .unwrap();
    assert_eq!(next_event(&events).await, Event::Serving);
    (service, events)
}

async fn next_event(events: &async_channel::Receiver<Event>) -> Event {
    tokio::time::timeout(Duration::from_secs(5), events.recv())
        .await
        .expect("the shell heard nothing")
        .unwrap()
}

async fn shown(events: &async_channel::Receiver<Event>) -> (u32, AccessRequest) {
    match next_event(events).await {
        Event::Access { ticket, request } => (ticket, request),
        other => panic!("{other:?}"),
    }
}

type Response = zbus::Result<(u32, Options)>;

/// Calls AccessDialog, which answers once the user did
fn access(
    connection: &Connection,
    token: &str,
    options: HashMap<&'static str, Value<'static>>,
) -> tokio::task::JoinHandle<Response> {
    let connection = connection.clone();
    let handle = handle(token);
    tokio::spawn(async move {
        let body = (
            handle,
            APP,
            "",
            "Use the camera?",
            "App wants to use the camera",
            "You can change this later.",
            options,
        );
        call(&connection, ACCESS, "AccessDialog", &body).await
    })
}

async fn response(call: tokio::task::JoinHandle<Response>) -> (u32, Options) {
    tokio::time::timeout(Duration::from_secs(5), call)
        .await
        .expect("no answer came")
        .unwrap()
        .unwrap()
}

/// Calls Close on the request at `token`
async fn close(connection: &Connection, token: &str) -> zbus::Result<()> {
    connection
        .call_method(
            Some(NAME),
            handle(token),
            Some("org.freedesktop.impl.portal.Request"),
            "Close",
            &(),
        )
        .await?;
    Ok(())
}

#[tokio::test]
async fn asks_the_shell_for_access() {
    let Some(mut fixture) = Fixture::new() else {
        return;
    };
    fixture.start(&[]).await;
    let connection = fixture.connect().await;

    // Without a shell there is nobody to ask
    let (answer, results) = response(access(&connection, "none", HashMap::new())).await;
    assert_eq!(answer, 2);
    assert!(results.is_empty());

    let (service, events) = shell(&fixture).await;
    let choices = vec![(
        "camera".to_owned(),
        "Camera".to_owned(),
        vec![
            ("front".to_owned(), "Front".to_owned()),
            ("back".to_owned(), "Back".to_owned()),
        ],
        "back".to_owned(),
    )];
    let options = HashMap::from([
        ("grant_label", Value::from("Allow")),
        ("icon", Value::from("camera-web-symbolic")),
        ("choices", Value::from(choices)),
    ]);
    let pending = access(&connection, "granted", options);
    let (ticket, request) = shown(&events).await;
    assert_eq!(request.app_id, APP);
    assert_eq!(request.title, "Use the camera?");
    assert_eq!(request.subtitle, "App wants to use the camera");
    assert_eq!(request.body, "You can change this later.");
    assert_eq!(request.grant_label, "Allow");
    assert_eq!(request.deny_label, "");
    assert_eq!(request.icon, "camera-web-symbolic");
    assert_eq!(request.choices[0].options.len(), 2);
    assert_eq!(request.choices[0].selected, "back");
    service.grant(ticket, &["front".to_owned()]);
    let (answer, results) = response(pending).await;
    assert_eq!(answer, 0);
    assert_eq!(
        *results["choices"],
        Value::from(vec![("camera".to_owned(), "front".to_owned())])
    );

    let pending = access(&connection, "denied", HashMap::new());
    let (ticket, _) = shown(&events).await;
    service.deny(ticket);
    let (answer, results) = response(pending).await;
    assert_eq!(answer, 1);
    assert!(results.is_empty());

    // The request object is gone with the answer
    assert!(close(&connection, "denied").await.is_err());
}

#[tokio::test]
async fn closing_a_request_takes_the_dialog_down() {
    let Some(mut fixture) = Fixture::new() else {
        return;
    };
    fixture.start(&[]).await;
    let connection = fixture.connect().await;
    let (_service, events) = shell(&fixture).await;

    let pending = access(&connection, "closed", HashMap::new());
    let (ticket, _) = shown(&events).await;
    // Another program cannot close what xdg-desktop-portal asked for
    assert_stranger_cannot_close(&fixture, "closed");
    assert!(events.is_empty());
    // One that waits for its turn, and is closed before it comes
    let waiting = access(&connection, "waiting", HashMap::new());
    while close(&connection, "waiting").await.is_err() {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(response(waiting).await.0, 2);
    assert!(events.is_empty());

    close(&connection, "closed").await.unwrap();
    assert_eq!(response(pending).await.0, 2);
    assert_eq!(next_event(&events).await, Event::Closed { ticket });

    // So does a caller that leaves the bus without closing
    let leaving = fixture.connect().await;
    let pending = access(&leaving, "left", HashMap::new());
    let (ticket, _) = shown(&events).await;
    pending.abort();
    let _ = pending.await;
    leaving.close().await.unwrap();
    assert_eq!(next_event(&events).await, Event::Closed { ticket });
}

#[tokio::test]
async fn answers_when_the_shell_goes_away() {
    let Some(mut fixture) = Fixture::new() else {
        return;
    };
    fixture.start(&[]).await;
    let connection = fixture.connect().await;
    let (service, events) = shell(&fixture).await;

    let pending = access(&connection, "restart", HashMap::new());
    shown(&events).await;
    drop(service);
    assert_eq!(response(pending).await.0, 2);
}

/// Calls Close from another program than the one the portal takes calls from
fn assert_stranger_cannot_close(fixture: &Fixture, token: &str) {
    let output = std::process::Command::new("gdbus")
        .args(["call", "--address", &fixture.bus.address, "--dest", NAME])
        .arg("--object-path")
        .arg(handle(token).as_str())
        .args(["--method", "org.freedesktop.impl.portal.Request.Close"])
        .output();
    let Ok(output) = output else {
        eprintln!("Skipped: gdbus is not installed");
        return;
    };
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(error.contains("NotAllowed"), "{error}");
}

/// The error of a call that must be refused, noting what was called
async fn refused<B: serde::Serialize + zbus::zvariant::DynamicType>(
    connection: &Connection,
    called: &mut Vec<String>,
    interface: &str,
    method: &str,
    body: &B,
) {
    let error = connection
        .call_method(Some(NAME), PATH, Some(interface), method, body)
        .await
        .expect_err(method);
    assert_eq!(
        error_name(&error).as_deref(),
        Some("org.freedesktop.portal.Error.NotAllowed"),
        "{interface}.{method}"
    );
    called.push(format!("{interface}.{method}"));
}

#[tokio::test]
async fn refuses_every_call_from_other_programs() {
    let Some(mut fixture) = Fixture::new() else {
        return;
    };
    // This test is then just another program
    fixture.frontend = "/bin/sh".into();
    fixture.start(&[]).await;
    let c = &fixture.connect().await;
    let called = &mut Vec::new();
    let none = Options::new();
    let request = handle("refused");

    let question = (&request, APP, "", "Title", "Subtitle", "Body", &none);
    refused(c, called, ACCESS, "AccessDialog", &question).await;
    let apps = vec!["org.example.Viewer"];
    let chooser = (&request, APP, "", &apps, &none);
    refused(c, called, APP_CHOOSER, "ChooseApplication", &chooser).await;
    let update = (&request, &apps);
    refused(c, called, APP_CHOOSER, "UpdateChoices", &update).await;
    refused(c, called, BACKGROUND, "GetAppState", &()).await;
    let background = (&request, APP, "App");
    refused(c, called, BACKGROUND, "NotifyBackground", &background).await;
    let email = (&request, APP, "", &none);
    refused(c, called, EMAIL, "ComposeEmail", &email).await;
    let inhibit = (&request, APP, "", 8u32, &none);
    refused(c, called, INHIBIT, "Inhibit", &inhibit).await;
    let added = (APP, "id", &none);
    refused(c, called, NOTIFICATION, "AddNotification", &added).await;
    let removed = (APP, "id");
    refused(c, called, NOTIFICATION, "RemoveNotification", &removed).await;
    let namespaces = (Vec::<String>::new(),);
    refused(c, called, SETTINGS, "ReadAll", &namespaces).await;
    let key = ("io.liri.fluo.background", "mode");
    refused(c, called, SETTINGS, "Read", &key).await;
    let wallpaper = (&request, APP, "", "file:///picture.png", &none);
    refused(c, called, WALLPAPER, "SetWallpaperURI", &wallpaper).await;

    let lockdown = Proxy::new(c, NAME, PATH, LOCKDOWN).await.unwrap();
    let error = lockdown
        .set_property("disable-camera", true)
        .await
        .unwrap_err();
    assert!(error.to_string().contains("AccessDenied"), "{error}");

    let devices: Vec<(&str, &Options, &Options)> = Vec::new();
    let usb = (&request, "", APP, &devices, &none);
    refused(c, called, USB, "AcquireDevices", &usb).await;

    let account = (&request, APP, "", &none);
    refused(c, called, ACCOUNT, "GetUserInformation", &account).await;

    let icon = Value::from("icon");
    let prepare = (&request, APP, "", "Name", &icon, &none);
    refused(c, called, DYNAMIC_LAUNCHER, "PrepareInstall", &prepare).await;
    let token = (APP, &none);
    refused(c, called, DYNAMIC_LAUNCHER, "RequestInstallToken", &token).await;

    let session = handle("monitor");
    let monitor = (&request, &session, APP, "");
    refused(c, called, INHIBIT, "CreateMonitor", &monitor).await;
    refused(c, called, INHIBIT, "QueryEndResponse", &(&session,)).await;

    // Nothing is left out: every method the backend exports was tried
    let xml = fdo::IntrospectableProxy::builder(c)
        .destination(NAME)
        .unwrap()
        .path(PATH)
        .unwrap()
        .build()
        .await
        .unwrap()
        .introspect()
        .await
        .unwrap();
    let mut exported = Vec::new();
    let mut interface = "";
    for line in xml.lines().map(str::trim) {
        let name = || line.split('"').nth(1).unwrap_or_default();
        if line.starts_with("<interface ") {
            interface = name();
        } else if line.starts_with("<method ")
            && interface.starts_with("org.freedesktop.impl.portal.")
        {
            exported.push(format!("{interface}.{}", name()));
        }
    }
    exported.sort();
    called.sort();
    assert_eq!(&exported, called);
}

/// Calls ChooseApplication, which answers once the user did
fn choose(
    connection: &Connection,
    token: &str,
    choices: &[&'static str],
    options: HashMap<&'static str, Value<'static>>,
) -> tokio::task::JoinHandle<Response> {
    let connection = connection.clone();
    let handle = handle(token);
    let choices = choices.to_vec();
    tokio::spawn(async move {
        let body = (handle, APP, "", choices, options);
        call(&connection, APP_CHOOSER, "ChooseApplication", &body).await
    })
}

async fn update_choices(connection: &Connection, token: &str, choices: &[&str]) {
    let body = (handle(token), choices);
    call::<_, ()>(connection, APP_CHOOSER, "UpdateChoices", &body)
        .await
        .unwrap();
}

async fn applications_shown(events: &async_channel::Receiver<Event>) -> (u32, AppChooserRequest) {
    match next_event(events).await {
        Event::AppChooser { ticket, request } => (ticket, request),
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn asks_the_shell_which_application_to_use() {
    let Some(mut fixture) = Fixture::new() else {
        return;
    };
    fixture.start(&[]).await;
    let connection = fixture.connect().await;

    // Without a shell there is nobody to ask
    let (answer, results) = response(choose(&connection, "none", &["one"], HashMap::new())).await;
    assert_eq!(answer, 2);
    assert!(results.is_empty());

    let (service, events) = shell(&fixture).await;
    let options = HashMap::from([
        ("last_choice", Value::from("two")),
        ("uri", Value::from("https://example.org/")),
        ("filename", Value::from("page.html")),
    ]);
    let pending = choose(&connection, "chosen", &["one", "two"], options);
    let (ticket, request) = applications_shown(&events).await;
    assert_eq!(request.app_id, APP);
    assert_eq!(request.choices, ["one", "two"]);
    assert_eq!(request.last_choice, "two");
    assert_eq!(request.uri, "https://example.org/");
    assert_eq!(request.filename, "page.html");

    update_choices(&connection, "chosen", &["two", "three"]).await;
    assert_eq!(
        next_event(&events).await,
        Event::Choices {
            ticket,
            choices: vec!["two".into(), "three".into()]
        }
    );
    service.choose(ticket, "three");
    let (answer, results) = response(pending).await;
    assert_eq!(answer, 0);
    assert_eq!(*results["choice"], Value::from("three"));

    // The request is over: there is nothing to update
    let gone = (handle("chosen"), vec!["one"]);
    let error = call::<_, ()>(&connection, APP_CHOOSER, "UpdateChoices", &gone)
        .await
        .unwrap_err();
    assert_eq!(
        error_name(&error).as_deref(),
        Some("org.freedesktop.portal.Error.NotFound")
    );

    let pending = choose(&connection, "cancelled", &["one"], HashMap::new());
    let (ticket, _) = applications_shown(&events).await;
    service.deny(ticket);
    let (answer, results) = response(pending).await;
    assert_eq!(answer, 1);
    assert!(results.is_empty());

    let pending = choose(&connection, "closed", &["one"], HashMap::new());
    let (ticket, _) = applications_shown(&events).await;
    close(&connection, "closed").await.unwrap();
    assert_eq!(response(pending).await.0, 2);
    assert_eq!(next_event(&events).await, Event::Closed { ticket });
}

#[tokio::test]
async fn names_requests_apart_across_interfaces() {
    let Some(mut fixture) = Fixture::new() else {
        return;
    };
    fixture.start(&[]).await;
    let connection = fixture.connect().await;
    let (service, events) = shell(&fixture).await;

    // The first request of each interface, at the same time
    let allowed = access(&connection, "access", HashMap::new());
    let (first, _) = shown(&events).await;
    let chosen = choose(&connection, "chooser", &["one"], HashMap::new());
    close(&connection, "access").await.unwrap();
    assert_eq!(response(allowed).await.0, 2);

    assert_eq!(next_event(&events).await, Event::Closed { ticket: first });
    let (ticket, _) = applications_shown(&events).await;
    service.choose(ticket, "one");
    assert_eq!(response(chosen).await.0, 0);
}
