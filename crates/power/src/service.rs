// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! Following logind, UPower and the power profiles, and doing what they are
//! asked.

use std::{sync::Arc, thread};

use async_channel::{Receiver, Sender};
use fluo_logind::{
    ManagerProxy,
    power::{self, Action},
};
use futures_util::{StreamExt, future::join_all, stream};
use zbus::{Connection, DBusError, fdo, names::InterfaceName};

use crate::{
    Device, Devices, PowerProfiles, profiles,
    state::{Login1, UPower},
    watch_devices, watch_profiles,
};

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
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Login1(Login1),
    UPower(UPower),
    /// The devices with a battery, of the computer and around it
    Batteries(Vec<Device>),
    PowerProfiles(PowerProfiles),
    Failed(Failure),
    /// A power profile that could not be chosen
    ProfileFailed {
        /// The D-Bus name of the error
        name: String,
        message: String,
    },
}

enum Command {
    Refresh,
    Trigger(Action),
    SetProfile(String),
}

type Sink = dyn Fn(Event) -> bool + Send + Sync;

/// Follows logind, UPower and the power profiles until it is dropped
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

    /// Asks for a power profile to be the active one. The change, or a
    /// failure, comes as an event. Returns false when the service is not
    /// running.
    pub fn set_power_profile(&self, profile: impl Into<String>) -> bool {
        self.commands
            .try_send(Command::SetProfile(profile.into()))
            .is_ok()
    }
}

enum Input {
    Command(Command),
    Closed,
    Owner(fdo::NameOwnerChanged),
    Properties(fdo::PropertiesChanged),
    Devices(Devices),
    Profiles(PowerProfiles),
}

struct Worker {
    connection: Connection,
    manager: ManagerProxy<'static>,
    properties: fdo::PropertiesProxy<'static>,
    sink: Arc<Sink>,
    login1: Login1,
    upower: UPower,
    batteries: Vec<Device>,
    profiles: PowerProfiles,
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
    // Without one of these the rest still works
    let devices = watch_devices(&connection)
        .await
        .inspect_err(|error| eprintln!("fluo-power: cannot follow the batteries: {error}"))
        .ok();
    let profiles = watch_profiles(&connection)
        .await
        .inspect_err(|error| eprintln!("fluo-power: cannot follow the power profiles: {error}"))
        .ok();

    let mut worker = Worker {
        connection,
        manager,
        properties,
        sink,
        login1: Login1::default(),
        upower: UPower::default(),
        batteries: Vec::new(),
        profiles: PowerProfiles::default(),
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
    if let Some(devices) = devices {
        inputs.push(devices.map(Input::Devices).boxed_local());
    }
    if let Some(profiles) = profiles {
        inputs.push(profiles.map(Input::Profiles).boxed_local());
    }
    while let Some(input) = inputs.next().await {
        match input {
            Input::Closed => break,
            Input::Command(Command::Refresh) => worker.refresh().await,
            Input::Command(Command::Trigger(action)) => worker.trigger(action),
            Input::Owner(signal) => worker.owner_changed(signal).await,
            Input::Properties(signal) => worker.properties_changed(signal).await,
            Input::Command(Command::SetProfile(profile)) => worker.set_profile(profile),
            Input::Devices(devices) => worker.set_batteries(devices),
            Input::Profiles(profiles) => worker.set_profiles(profiles),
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

    /// Does not wait for the change, which the service reports
    fn set_profile(&mut self, profile: String) {
        if !self.profiles.available {
            self.emit(Event::ProfileFailed {
                name: SERVICE_UNKNOWN.into(),
                message: "no power profiles service is available".into(),
            });
            return;
        }
        let connection = self.connection.clone();
        let sink = self.sink.clone();
        self.connection
            .executor()
            .spawn(
                async move {
                    if let Err(error) = profiles::set_active(&connection, &profile).await {
                        let (name, message) = describe(&error);
                        sink(Event::ProfileFailed { name, message });
                    }
                },
                "fluo-power profile",
            )
            .detach();
    }

    fn set_batteries(&mut self, devices: Devices) {
        let batteries: Vec<Device> = devices.batteries().cloned().collect();
        if batteries != self.batteries {
            self.batteries = batteries.clone();
            self.emit(Event::Batteries(batteries));
        }
    }

    fn set_profiles(&mut self, profiles: PowerProfiles) {
        if profiles != self.profiles {
            self.profiles = profiles.clone();
            self.emit(Event::PowerProfiles(profiles));
        }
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
