// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! `org.freedesktop.impl.portal.Notification`, version 2, on top of the
//! notification server the shell runs (`org.freedesktop.Notifications`).
//!
//! Actions exported by the application (`app.` ones) go straight to it
//! through `org.freedesktop.Application`. Any other action, or one of an
//! application that is not on the bus, comes back to xdg-desktop-portal as
//! `ActionInvoked`.

use std::{
    collections::HashMap,
    env,
    fs::{self, File},
    io,
    os::{
        fd::{AsFd, OwnedFd},
        unix::fs::{DirBuilderExt, FileExt},
    },
    path::PathBuf,
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use fluo_xdg::{
    base_dirs,
    desktop_entry::{self, DesktopEntry},
};
use futures_util::StreamExt;
use zbus::{
    Connection, interface,
    message::Header,
    names::WellKnownName,
    object_server::SignalEmitter,
    proxy,
    zvariant::{ObjectPath, OwnedValue, Value},
};

use crate::{
    frontend,
    portal::{Error, Options, OptionsExt, PATH, owned},
};

/// The largest icon or sound read from an application
const MAX_FILE_SIZE: u64 = 16 << 20;

/// How long an application gets to take an action
const ACTIVATION_TIMEOUT: Duration = Duration::from_secs(25);

#[proxy(
    interface = "org.freedesktop.Notifications",
    default_service = "org.freedesktop.Notifications",
    default_path = "/org/freedesktop/Notifications"
)]
trait Notifications {
    fn get_capabilities(&self) -> zbus::Result<Vec<String>>;
    #[allow(clippy::too_many_arguments)]
    fn notify(
        &self,
        app_name: &str,
        replaces_id: u32,
        app_icon: &str,
        summary: &str,
        body: &str,
        actions: &[&str],
        hints: &Options,
        expire_timeout: i32,
    ) -> zbus::Result<u32>;
    fn close_notification(&self, id: u32) -> zbus::Result<()>;
    #[zbus(signal)]
    fn action_invoked(&self, id: u32, action_key: String) -> zbus::Result<()>;
    #[zbus(signal)]
    fn activation_token(&self, id: u32, activation_token: String) -> zbus::Result<()>;
    #[zbus(signal)]
    fn notification_closed(&self, id: u32, reason: u32) -> zbus::Result<()>;
}

/// What clicking the notification or a button does
#[derive(Debug, PartialEq)]
struct Action {
    /// Empty for the default action of a notification that names none: it
    /// brings the application to the front
    name: String,
    target: Option<OwnedValue>,
}

impl Clone for Action {
    fn clone(&self) -> Self {
        Self {
            name: self.name.clone(),
            target: self
                .target
                .as_ref()
                .and_then(|target| target.try_clone().ok()),
        }
    }
}

/// A portal notification in the terms of `org.freedesktop.Notifications`
#[derive(Debug, Default)]
struct Converted {
    summary: String,
    body: Option<String>,
    markup_body: Option<String>,
    app_icon: String,
    icon_file: Option<OwnedFd>,
    sound_file: Option<OwnedFd>,
    /// Key and label, in order
    actions: Vec<(String, String)>,
    targets: HashMap<String, Action>,
    hints: Options,
    show_as_new: bool,
}

impl Converted {
    fn new(app_id: &str, notification: &Options) -> Self {
        let mut converted = Converted {
            summary: notification.string("title").unwrap_or_default().to_owned(),
            body: notification.string("body").map(str::to_owned),
            markup_body: notification.string("markup-body").map(str::to_owned),
            ..Default::default()
        };

        if !app_id.is_empty() {
            converted
                .hints
                .insert("desktop-entry".into(), owned(app_id.to_owned()));
        }
        let urgency: u8 = match notification.string("priority") {
            Some("low") => 0,
            Some("urgent") => 2,
            _ => 1,
        };
        converted.hints.insert("urgency".into(), owned(urgency));
        if let Some(category) = notification.string("category") {
            converted
                .hints
                .insert("category".into(), owned(category.to_owned()));
        }
        for hint in notification.strings("display-hint") {
            match hint.as_str() {
                "transient" => {
                    converted.hints.insert("transient".into(), owned(true));
                }
                "persistent" => {
                    converted.hints.insert("resident".into(), owned(true));
                }
                "show-as-new" => converted.show_as_new = true,
                _ => {}
            }
        }

        match notification.value("icon") {
            Some(Value::Str(name)) => converted.app_icon = name.to_string(),
            Some(icon) => match serialized(icon) {
                Some(("themed", Value::Array(names))) => {
                    if let Some(Value::Str(name)) = names.iter().next() {
                        converted.app_icon = name.to_string();
                    }
                }
                Some(("file-descriptor", Value::Fd(fd))) => {
                    converted.icon_file = fd.as_fd().try_clone_to_owned().ok();
                }
                _ => {}
            },
            None => {}
        }
        match notification.value("sound") {
            Some(Value::Str(sound)) if sound.as_str() == "silent" => {
                converted.hints.insert("suppress-sound".into(), owned(true));
            }
            Some(sound) => {
                if let Some(("file-descriptor", Value::Fd(fd))) = serialized(sound) {
                    converted.sound_file = fd.as_fd().try_clone_to_owned().ok();
                }
            }
            None => {}
        }

        // Clicking the notification always does something
        let default = Action {
            name: notification
                .string("default-action")
                .unwrap_or_default()
                .to_owned(),
            target: target(notification.value("default-action-target")),
        };
        converted.actions.push(("default".into(), String::new()));
        converted.targets.insert("default".into(), default);
        if let Some(Value::Array(buttons)) = notification.value("buttons") {
            for (index, button) in buttons.iter().enumerate() {
                let Value::Dict(button) = unwrap(button) else {
                    continue;
                };
                let (Some(label), Some(name)) = (button.string("label"), button.string("action"))
                else {
                    continue;
                };
                if label.is_empty() || name.is_empty() {
                    continue;
                }
                let key = format!("button-{index}");
                converted.actions.push((key.clone(), label.to_owned()));
                let action = Action {
                    name: name.to_owned(),
                    target: target(button.value("target")),
                };
                converted.targets.insert(key, action);
            }
        }
        converted
    }

    /// The body as a server with or without `body-markup` takes it
    fn body(&self, markup: bool) -> String {
        match (&self.body, &self.markup_body, markup) {
            (_, Some(body), true) => body.clone(),
            (Some(body), _, true) => escape(body),
            (Some(body), _, false) => body.clone(),
            (None, Some(body), false) => strip_markup(body),
            (None, None, _) => String::new(),
        }
    }
}

/// A serialized icon or sound: `(sv)`
fn serialized<'a>(value: &'a Value<'static>) -> Option<(&'a str, &'a Value<'static>)> {
    let Value::Structure(structure) = unwrap(value) else {
        return None;
    };
    match structure.fields() {
        [Value::Str(kind), inner] => Some((kind.as_str(), unwrap(inner))),
        _ => None,
    }
}

/// The value inside any variants
fn unwrap<'a>(mut value: &'a Value<'static>) -> &'a Value<'static> {
    while let Value::Value(inner) = value {
        value = inner;
    }
    value
}

fn target(value: Option<&Value<'static>>) -> Option<OwnedValue> {
    value.and_then(|value| OwnedValue::try_from(value.try_clone().ok()?).ok())
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn strip_markup(markup: &str) -> String {
    let mut text = String::with_capacity(markup.len());
    let mut in_tag = false;
    for c in markup.chars() {
        match c {
            '<' => in_tag = true,
            '>' if in_tag => in_tag = false,
            c if !in_tag => text.push(c),
            _ => {}
        }
    }
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

/// Icons and sounds that applications pass as file descriptors, written
/// where the notification server can read them
struct Files {
    dir: Option<PathBuf>,
    next: AtomicU64,
}

impl Files {
    fn new() -> Self {
        let dir = base_dirs::runtime_dir().map(|dir| dir.join("xdg-desktop-portal-fluo"));
        if let Some(dir) = &dir {
            // Left over from an earlier run
            let _ = fs::remove_dir_all(dir);
            if let Err(error) = fs::DirBuilder::new().mode(0o700).create(dir) {
                eprintln!("Cannot keep notification images: {error}");
                return Self {
                    dir: None,
                    next: AtomicU64::new(0),
                };
            }
        }
        Self {
            dir,
            next: AtomicU64::new(0),
        }
    }

    fn store(&self, fd: OwnedFd) -> io::Result<PathBuf> {
        let dir = self
            .dir
            .as_ref()
            .ok_or_else(|| io::Error::other("XDG_RUNTIME_DIR is not set"))?;
        let bytes = read_all(&File::from(fd))?;
        let number = self.next.fetch_add(1, Ordering::Relaxed);
        let path = dir.join(format!("{number}.{}", extension(&bytes)));
        fs::write(&path, bytes)?;
        Ok(path)
    }
}

// From the start, wherever the shared offset is
fn read_all(file: &File) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    let mut buffer = [0; 64 * 1024];
    loop {
        let read = file.read_at(&mut buffer, bytes.len() as u64)?;
        if read == 0 {
            return Ok(bytes);
        }
        bytes.extend_from_slice(&buffer[..read]);
        if bytes.len() as u64 > MAX_FILE_SIZE {
            return Err(io::Error::other("the file is too large"));
        }
    }
}

fn extension(bytes: &[u8]) -> &'static str {
    if bytes.starts_with(b"\x89PNG") {
        "png"
    } else if bytes.starts_with(b"\xFF\xD8\xFF") {
        "jpg"
    } else if bytes.starts_with(b"OggS") {
        "ogg"
    } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WAVE") {
        "wav"
    } else if String::from_utf8_lossy(&bytes[..bytes.len().min(1024)]).contains("<svg") {
        "svg"
    } else {
        "bin"
    }
}

struct Shown {
    server_id: u32,
    targets: HashMap<String, Action>,
    files: Vec<PathBuf>,
}

impl Drop for Shown {
    fn drop(&mut self) {
        for file in &self.files {
            let _ = fs::remove_file(file);
        }
    }
}

#[derive(Default)]
struct State {
    /// By application ID and the application's notification ID
    shown: HashMap<(String, String), Shown>,
    /// Activation tokens for the next action, by server ID
    tokens: HashMap<u32, String>,
}

impl State {
    fn by_server(&self, server_id: u32) -> Option<(&(String, String), &Shown)> {
        self.shown
            .iter()
            .find(|(_, shown)| shown.server_id == server_id)
    }
}

pub(crate) struct Notification {
    state: Arc<Mutex<State>>,
    files: Files,
    server: NotificationsProxy<'static>,
}

impl Notification {
    pub(crate) async fn new(connection: &Connection) -> zbus::Result<Self> {
        Ok(Self {
            state: Arc::default(),
            files: Files::new(),
            server: NotificationsProxy::new(connection).await?,
        })
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|error| error.into_inner())
    }
}

#[interface(name = "org.freedesktop.impl.portal.Notification")]
impl Notification {
    async fn add_notification(
        &self,
        #[zbus(connection)] connection: &Connection,
        #[zbus(header)] header: Header<'_>,
        app_id: &str,
        id: &str,
        notification: Options,
    ) -> Result<(), Error> {
        frontend::check(connection, &header).await?;
        let mut converted = Converted::new(app_id, &notification);
        let mut files = Vec::new();
        for (fd, hint) in [
            (converted.icon_file.take(), "image-path"),
            (converted.sound_file.take(), "sound-file"),
        ] {
            let Some(fd) = fd else {
                continue;
            };
            match self.files.store(fd) {
                Ok(path) => {
                    converted
                        .hints
                        .insert(hint.into(), owned(path.to_string_lossy().into_owned()));
                    files.push(path);
                }
                Err(error) => eprintln!("Ignoring a notification file of {app_id}: {error}"),
            }
        }

        let markup = self
            .server
            .get_capabilities()
            .await
            .unwrap_or_default()
            .iter()
            .any(|capability| capability == "body-markup");
        let key = (app_id.to_owned(), id.to_owned());
        let previous = self.state().shown.get(&key).map(|shown| shown.server_id);
        let replaces_id = match previous {
            Some(server_id) if converted.show_as_new => {
                let _ = self.server.close_notification(server_id).await;
                0
            }
            Some(server_id) => server_id,
            None => 0,
        };
        let actions: Vec<&str> = converted
            .actions
            .iter()
            .flat_map(|(key, label)| [key.as_str(), label.as_str()])
            .collect();
        let server_id = self
            .server
            .notify(
                &app_name(app_id),
                replaces_id,
                &converted.app_icon,
                &converted.summary,
                &converted.body(markup),
                &actions,
                &converted.hints,
                -1,
            )
            .await
            .map_err(|error| Error::Failed(format!("the notification server: {error}")))?;
        let shown = Shown {
            server_id,
            targets: converted.targets,
            files,
        };
        // Replacing drops the files of the old one
        self.state().shown.insert(key, shown);
        Ok(())
    }

    async fn remove_notification(
        &self,
        #[zbus(connection)] connection: &Connection,
        #[zbus(header)] header: Header<'_>,
        app_id: &str,
        id: &str,
    ) -> Result<(), Error> {
        frontend::check(connection, &header).await?;
        let key = (app_id.to_owned(), id.to_owned());
        let removed = self.state().shown.remove(&key);
        if let Some(shown) = removed
            && let Err(error) = self.server.close_notification(shown.server_id).await
        {
            eprintln!("Could not withdraw a notification of {app_id}: {error}");
        }
        Ok(())
    }

    /// No categories or button purposes get special treatment
    #[zbus(property)]
    fn supported_options(&self) -> Options {
        Options::new()
    }

    #[zbus(property, name = "version")]
    fn version(&self) -> u32 {
        2
    }

    #[zbus(signal)]
    async fn action_invoked(
        emitter: &SignalEmitter<'_>,
        app_id: &str,
        id: &str,
        action: &str,
        parameter: Vec<OwnedValue>,
    ) -> zbus::Result<()>;
}

/// The name of an application for people, from its desktop entry
fn app_name(app_id: &str) -> String {
    let locale = ["LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .find_map(|name| env::var(name).ok().filter(|value| !value.is_empty()));
    desktop_entry::find(app_id, &base_dirs::data_dirs())
        .and_then(|path| DesktopEntry::load(&path).ok())
        .map(|entry| entry.name(locale.as_deref()))
        .unwrap_or_else(|| app_id.to_owned())
}

/// Follows the notification server: actions, activation tokens and closed
/// notifications
pub(crate) async fn follow(connection: Connection) {
    let Ok(iface) = connection
        .object_server()
        .interface::<_, Notification>(PATH)
        .await
    else {
        return;
    };
    let (state, server) = {
        let notification = iface.get().await;
        (notification.state.clone(), notification.server.clone())
    };
    let streams = async {
        Ok::<_, zbus::Error>((
            server.receive_action_invoked().await?,
            server.receive_activation_token().await?,
            server.receive_notification_closed().await?,
        ))
    };
    let (mut invoked, mut tokens, mut closed) = match streams.await {
        Ok(streams) => streams,
        Err(error) => {
            eprintln!("Cannot follow the notification server: {error}");
            return;
        }
    };
    let lock = || state.lock().unwrap_or_else(|error| error.into_inner());
    loop {
        tokio::select! {
            Some(signal) = tokens.next() => {
                if let Ok(args) = signal.args() {
                    lock().tokens.insert(args.id, args.activation_token);
                }
            }
            Some(signal) = invoked.next() => {
                let Ok(args) = signal.args() else { continue };
                let found = {
                    let mut state = lock();
                    let token = state.tokens.remove(&args.id);
                    state.by_server(args.id).and_then(|((app_id, id), shown)| {
                        let action = shown.targets.get(&args.action_key)?.clone();
                        Some((app_id.clone(), id.clone(), action, token))
                    })
                };
                if let Some((app_id, id, action, token)) = found {
                    let emitter = iface.signal_emitter().to_owned();
                    let connection = connection.clone();
                    tokio::spawn(async move {
                        invoke(&connection, &emitter, &app_id, &id, action, token).await;
                    });
                }
            }
            Some(signal) = closed.next() => {
                let Ok(args) = signal.args() else { continue };
                let mut state = lock();
                state.tokens.remove(&args.id);
                state.shown.retain(|_, shown| shown.server_id != args.id);
            }
            else => break,
        }
    }
}

/// Runs an action in the application, or tells xdg-desktop-portal about it
async fn invoke(
    connection: &Connection,
    emitter: &SignalEmitter<'_>,
    app_id: &str,
    id: &str,
    action: Action,
    token: Option<String>,
) {
    let mut platform_data = Options::new();
    if let Some(token) = &token {
        platform_data.insert("activation-token".into(), owned(token.clone()));
        // For older toolkits
        platform_data.insert("desktop-startup-id".into(), owned(token.clone()));
    }
    let target: Vec<OwnedValue> = action.target.into_iter().collect();

    if action.name.is_empty() {
        if let Err(error) = activate(connection, app_id, Call::Activate(&platform_data)).await {
            eprintln!("Could not bring {app_id} to the front: {error}");
        }
        return;
    }
    if let Some(name) = action.name.strip_prefix("app.") {
        let call = Call::ActivateAction(name, &target, &platform_data);
        if activate(connection, app_id, call).await.is_ok() {
            return;
        }
    }

    let mut parameter = target;
    if token.is_some() {
        parameter.push(owned(Value::from(platform_data)));
    }
    if let Err(error) =
        Notification::action_invoked(emitter, app_id, id, &action.name, parameter).await
    {
        eprintln!("Could not emit ActionInvoked: {error}");
    }
}

/// A call to the application's `org.freedesktop.Application`
enum Call<'a> {
    Activate(&'a Options),
    ActivateAction(&'a str, &'a [OwnedValue], &'a Options),
}

/// Calls the application, starting it if it is D-Bus activatable
async fn activate(connection: &Connection, app_id: &str, call: Call<'_>) -> Result<(), String> {
    let name = WellKnownName::try_from(app_id).map_err(|error| error.to_string())?;
    let path = format!("/{}", app_id.replace('.', "/").replace('-', "_"));
    let path = ObjectPath::try_from(path.as_str()).map_err(|error| error.to_string())?;
    let interface = Some("org.freedesktop.Application");
    let reply = async {
        match call {
            Call::Activate(platform_data) => {
                connection
                    .call_method(Some(name), path, interface, "Activate", &(platform_data,))
                    .await
            }
            Call::ActivateAction(action, target, platform_data) => {
                let body = (action, target, platform_data);
                connection
                    .call_method(Some(name), path, interface, "ActivateAction", &body)
                    .await
            }
        }
    };
    match tokio::time::timeout(ACTIVATION_TIMEOUT, reply).await {
        Ok(Ok(_)) => Ok(()),
        Ok(Err(error)) => Err(error.to_string()),
        Err(_) => Err("it did not answer".into()),
    }
}

#[cfg(test)]
mod tests {
    use zbus::zvariant::{LE, Structure, serialized::Context, to_bytes};

    use super::*;

    /// Options as they arrive over D-Bus
    fn notification(entries: Vec<(&str, Value<'static>)>) -> Options {
        let map: HashMap<&str, Value<'static>> = entries.into_iter().collect();
        let context = Context::new_dbus(LE, 0);
        let data = to_bytes(context, &map).unwrap();
        data.deserialize::<Options>().unwrap().0
    }

    fn button(
        label: &str,
        action: &str,
        target: Option<Value<'static>>,
    ) -> HashMap<String, Value<'static>> {
        let mut button = HashMap::new();
        button.insert("label".to_owned(), Value::from(label.to_owned()));
        button.insert("action".to_owned(), Value::from(action.to_owned()));
        if let Some(target) = target {
            button.insert("target".to_owned(), target);
        }
        button
    }

    #[test]
    fn converts_text_hints_and_icons() {
        let themed = Structure::from(("themed", Value::from(vec!["mail-unread", "mail"])));
        let converted = Converted::new(
            "org.example.Mail",
            &notification(vec![
                ("title", Value::from("New mail")),
                ("body", Value::from("From <Ann>")),
                ("priority", Value::from("high")),
                ("category", Value::from("im.received")),
                (
                    "display-hint",
                    Value::from(vec!["transient", "persistent", "tray"]),
                ),
                ("icon", Value::from(themed)),
                ("sound", Value::from("silent")),
            ]),
        );
        assert_eq!(converted.summary, "New mail");
        assert_eq!(converted.app_icon, "mail-unread");
        assert_eq!(converted.body(false), "From <Ann>");
        assert_eq!(converted.body(true), "From &lt;Ann&gt;");
        let hint = |name: &str| converted.hints.get(name).map(|value| (**value).clone());
        assert_eq!(hint("desktop-entry"), Some(Value::from("org.example.Mail")));
        assert_eq!(hint("urgency"), Some(Value::from(1u8)));
        assert_eq!(hint("category"), Some(Value::from("im.received")));
        assert_eq!(hint("transient"), Some(Value::from(true)));
        assert_eq!(hint("resident"), Some(Value::from(true)));
        assert_eq!(hint("suppress-sound"), Some(Value::from(true)));
        assert!(!converted.show_as_new);
    }

    #[test]
    fn maps_priorities_to_urgencies() {
        for (priority, urgency) in [("low", 0u8), ("normal", 1), ("high", 1), ("urgent", 2)] {
            let converted =
                Converted::new("", &notification(vec![("priority", Value::from(priority))]));
            assert_eq!(
                *converted.hints["urgency"],
                Value::from(urgency),
                "{priority}"
            );
            assert!(!converted.hints.contains_key("desktop-entry"));
        }
    }

    #[test]
    fn markup_bodies_lose_their_tags_on_plain_servers() {
        let converted = Converted::new(
            "",
            &notification(vec![(
                "markup-body",
                Value::from("<b>Bold</b> &amp; <a href=\"x\">link</a>"),
            )]),
        );
        assert_eq!(
            converted.body(true),
            "<b>Bold</b> &amp; <a href=\"x\">link</a>"
        );
        assert_eq!(converted.body(false), "Bold & link");
    }

    #[test]
    fn turns_buttons_and_the_default_action_into_actions() {
        let converted = Converted::new(
            "",
            &notification(vec![
                ("default-action", Value::from("app.open")),
                (
                    "default-action-target",
                    Value::Value(Box::new(Value::from(7u32))),
                ),
                (
                    "buttons",
                    Value::from(vec![
                        button("Reply", "app.reply", Some(Value::from("thread"))),
                        button("", "app.hidden", None),
                        button("Mark read", "mark-read", None),
                    ]),
                ),
                ("display-hint", Value::from(vec!["show-as-new"])),
            ]),
        );
        assert_eq!(
            converted.actions,
            [
                ("default".to_owned(), String::new()),
                ("button-0".to_owned(), "Reply".to_owned()),
                ("button-2".to_owned(), "Mark read".to_owned()),
            ]
        );
        assert_eq!(converted.targets["default"].name, "app.open");
        assert_eq!(
            converted.targets["default"].target.as_deref(),
            Some(&Value::from(7u32))
        );
        assert_eq!(converted.targets["button-0"].name, "app.reply");
        assert_eq!(
            converted.targets["button-0"].target.as_deref(),
            Some(&Value::from("thread"))
        );
        assert_eq!(converted.targets["button-2"].target, None);
        assert!(converted.show_as_new);
    }

    #[test]
    fn without_a_default_action_clicking_brings_the_app_forward() {
        let converted = Converted::new("", &Options::new());
        assert_eq!(converted.targets["default"].name, "");
    }

    #[test]
    fn recognizes_file_types() {
        assert_eq!(extension(b"\x89PNG\r\n"), "png");
        assert_eq!(extension(b"\xFF\xD8\xFF\xE0"), "jpg");
        assert_eq!(extension(b"<?xml?><svg xmlns=\"\"/>"), "svg");
        assert_eq!(extension(b"OggS\0"), "ogg");
        assert_eq!(extension(b"RIFF\0\0\0\0WAVEfmt "), "wav");
        assert_eq!(extension(b"?"), "bin");
    }
}
