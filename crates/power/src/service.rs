// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! Following logind and UPower, and doing what logind is asked.

use std::{sync::Arc, thread};

use async_channel::{Receiver, Sender};
use fluo_logind::{
    ManagerProxy,
    power::{self, Action},
};
use futures_util::{StreamExt, future::join_all, stream};
use zbus::{Connection, DBusError, fdo, names::InterfaceName};

use crate::state::{Login1, UPower};

const LOGIND_NAME: &str = "org.freedesktop.login1";
const UPOWER_NAME: &str = "org.freedesktop.UPower";
const UPOWER_PATH: &str = "/org/freedesktop/UPower";
const SERVICE_UNKNOWN: &str = "org.freedesktop.DBus.Error.ServiceUnknown";

/// An action that logind refused or that failed
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    pub action: Action,
    /// The D-Bus name of the error, such as `org.freedesktop.DBus.Error.AccessDenied`
    pub name: String,
    pub message: String,
}

/// What changed, as the new state
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    Login1(Login1),
    UPower(UPower),
    Failed(Failure),
}

enum Command {
    Refresh,
    Trigger(Action),
}

type Sink = dyn Fn(Event) -> bool + Send + Sync;

/// Follows logind and UPower until it is dropped
pub struct Service {
    commands: Sender<Command>,
}

impl Service {
    /// Starts following the daemons on the system bus.
    ///
    /// `sink` gets every change, from another thread, and returns whether it
    /// still wants them. Nothing is reported until something differs from
    /// "unavailable, nothing allowed, on AC power".
    pub fn start(sink: impl Fn(Event) -> bool + Send + Sync + 'static) -> Service {
        Service::spawn(None, Arc::new(sink))
    }

    /// Starts following the daemons on a bus of the caller's
    pub fn start_on(
        connection: Connection,
        sink: impl Fn(Event) -> bool + Send + Sync + 'static,
    ) -> Service {
        Service::spawn(Some(connection), Arc::new(sink))
    }

    fn spawn(connection: Option<Connection>, sink: Arc<Sink>) -> Service {
        let (commands, receiver) = async_channel::unbounded();
        let spawned = thread::Builder::new()
            .name("fluo-power".into())
            .spawn(move || {
                zbus::block_on(async {
                    let connection = match connection {
                        Some(connection) => connection,
                        None => match Connection::system().await {
                            Ok(connection) => connection,
                            Err(error) => {
                                eprintln!("fluo-power: cannot reach the system bus: {error}");
                                return;
                            }
                        },
                    };
                    if let Err(error) = run(connection, receiver, sink).await {
                        eprintln!("fluo-power: {error}");
                    }
                })
            });
        if let Err(error) = spawned {
            // The receiver went with the closure, so nothing is queued
            eprintln!("fluo-power: cannot start a thread: {error}");
        }
        Service { commands }
    }

    /// Asks the daemons again, such as after the system policy changed
    pub fn refresh(&self) -> bool {
        self.commands.try_send(Command::Refresh).is_ok()
    }

    /// Asks logind to do an action, and reports a failure as an event. The
    /// user may be asked to authenticate first. Returns false when the service
    /// is not running, in which case there will be no event.
    pub fn trigger(&self, action: Action) -> bool {
        self.commands.try_send(Command::Trigger(action)).is_ok()
    }
}

enum Input {
    Command(Command),
    Closed,
    Owner(fdo::NameOwnerChanged),
    Properties(fdo::PropertiesChanged),
}

struct Worker {
    connection: Connection,
    manager: ManagerProxy<'static>,
    properties: fdo::PropertiesProxy<'static>,
    sink: Arc<Sink>,
    login1: Login1,
    upower: UPower,
    /// Whether the sink still wants events
    listening: bool,
}

async fn run(
    connection: Connection,
    commands: Receiver<Command>,
    sink: Arc<Sink>,
) -> zbus::Result<()> {
    let manager = ManagerProxy::new(&connection).await?;
    let properties = fdo::PropertiesProxy::builder(&connection)
        .destination(UPOWER_NAME)?
        .path(UPOWER_PATH)?
        .build()
        .await?;
    let owners = fdo::DBusProxy::new(&connection)
        .await?
        .receive_name_owner_changed()
        .await?;
    let changes = properties.receive_properties_changed().await?;

    let mut worker = Worker {
        connection,
        manager,
        properties,
        sink,
        login1: Login1::default(),
        upower: UPower::default(),
        listening: true,
    };
    worker.refresh().await;

    let mut inputs = stream::select_all([
        commands
            .map(Input::Command)
            .chain(stream::once(async { Input::Closed }))
            .boxed_local(),
        owners.map(Input::Owner).boxed_local(),
        changes.map(Input::Properties).boxed_local(),
    ]);
    while let Some(input) = inputs.next().await {
        match input {
            Input::Closed => break,
            Input::Command(Command::Refresh) => worker.refresh().await,
            Input::Command(Command::Trigger(action)) => worker.trigger(action),
            Input::Owner(signal) => worker.owner_changed(signal).await,
            Input::Properties(signal) => worker.properties_changed(signal).await,
        }
        if !worker.listening {
            break;
        }
    }
    Ok(())
}

impl Worker {
    async fn refresh(&mut self) {
        self.refresh_login1().await;
        self.refresh_upower().await;
    }

    async fn refresh_login1(&mut self) {
        let manager = &self.manager;
        let answers = join_all(
            Action::ALL
                .map(|action| async move { (action, power::capability(manager, action).await) }),
        )
        .await;
        self.set_login1(Login1::from_answers(answers));
    }

    async fn refresh_upower(&mut self) {
        let state = match self
            .properties
            .get_all(InterfaceName::from_static_str_unchecked(UPOWER_NAME))
            .await
        {
            Ok(properties) => UPower::from_properties(&properties),
            Err(_) => UPower::default(),
        };
        self.set_upower(state);
    }

    async fn owner_changed(&mut self, signal: fdo::NameOwnerChanged) {
        let Ok(args) = signal.args() else {
            return;
        };
        let gone = args.new_owner().is_none();
        match args.name().as_str() {
            // A daemon that goes away is forgotten, and one that comes back is asked again
            LOGIND_NAME if gone => self.set_login1(Login1::default()),
            LOGIND_NAME => self.refresh_login1().await,
            UPOWER_NAME if gone => self.set_upower(UPower::default()),
            UPOWER_NAME => self.refresh_upower().await,
            _ => {}
        }
    }

    async fn properties_changed(&mut self, signal: fdo::PropertiesChanged) {
        let Ok(args) = signal.args() else {
            return;
        };
        if args.interface_name().as_str() != UPOWER_NAME {
            return;
        }
        if !self.upower.available {
            // It answered before it was known to be there
            self.refresh_upower().await;
            return;
        }
        let mut state = self.upower;
        state.apply(
            args.changed_properties()
                .iter()
                .map(|(name, value)| (*name, value)),
        );
        self.set_upower(state);
    }

    /// Does not wait for the action, which may wait for the user
    fn trigger(&mut self, action: Action) {
        if !self.login1.available {
            self.emit(Event::Failed(Failure {
                action,
                name: SERVICE_UNKNOWN.into(),
                message: "systemd-logind is not available".into(),
            }));
            return;
        }
        let manager = self.manager.clone();
        let sink = self.sink.clone();
        self.connection
            .executor()
            .spawn(
                async move {
                    if let Err(error) = power::perform(&manager, action, true).await {
                        let (name, message) = describe(&error);
                        sink(Event::Failed(Failure {
                            action,
                            name,
                            message,
                        }));
                    }
                },
                "fluo-power action",
            )
            .detach();
    }

    fn set_login1(&mut self, state: Login1) {
        if state != self.login1 {
            self.login1 = state;
            self.emit(Event::Login1(state));
        }
    }

    fn set_upower(&mut self, state: UPower) {
        if state != self.upower {
            self.upower = state;
            self.emit(Event::UPower(state));
        }
    }

    fn emit(&mut self, event: Event) {
        if self.listening {
            self.listening = (self.sink)(event);
        }
    }
}

/// The D-Bus name and the message of an error
fn describe(error: &zbus::Error) -> (String, String) {
    match error {
        zbus::Error::MethodError(name, description, _) => {
            (name.to_string(), description.clone().unwrap_or_default())
        }
        zbus::Error::FDO(error) => (
            error.name().to_string(),
            error.description().unwrap_or_default().to_owned(),
        ),
        other => (
            "org.freedesktop.DBus.Error.Failed".to_owned(),
            other.to_string(),
        ),
    }
}
