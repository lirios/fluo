// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

use std::{sync::Arc, thread};

use async_channel::{Receiver, Sender};
use fluo_logind::{Blocker, ManagerProxy, Request, ScreenLock, sleep_blockers};
use futures_util::{StreamExt, stream};
use zbus::{Connection, DBusError, fdo, names::BusName, proxy::CacheProperties};

use crate::proxies::{LauncherProxy, SessionManagerProxy};

const MANAGER_NAME: &str = "io.liri.Fluo.SessionManager";
const LAUNCHER_NAME: &str = "io.liri.Fluo.Launcher";

/// What happened, as the new state
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// Whether fluo-session runs, and takes logout requests
    CanLogout(bool),
    /// Whether fluo-session runs, and takes launch requests
    CanLaunch(bool),
    /// Whether the login session was found in logind
    LoginAvailable(bool),
    /// From logind, as asked by `loginctl` or ScreenSaver.Lock, and before the
    /// system sleeps
    LockRequested,
    /// From logind, which checks with polkit who may ask
    UnlockRequested,
    LaunchFailed {
        app_id: String,
        message: String,
    },
    /// The applications that hold back logging out, when they change
    LogoutBlockers(Vec<Blocker>),
    /// Those that hold back switching users, when they change
    SwitchUserBlockers(Vec<Blocker>),
    /// Those whose locks keep the system from sleeping, when
    /// [`Service::refresh_sleep_blockers`] finds that they changed
    SleepBlockers(Vec<Blocker>),
    /// A logout was called off; [`Event::LogoutBlockers`] told why before
    LogoutBlocked,
}

enum Command {
    Logout,
    ForceLogout,
    RefreshSleepBlockers,
    LaunchApplication { app_id: String, uris: Vec<String> },
    LaunchAction { app_id: String, action: String },
    SetLockedHint(bool),
}

type Sink = dyn Fn(Event) -> bool + Send + Sync;

/// Follows fluo-session and the login session until it is dropped
pub struct Service {
    commands: Sender<Command>,
}

impl Service {
    /// Starts on the session and the system bus. `session_id` is the login
    /// session to follow, usually `$XDG_SESSION_ID`: without one, logind is
    /// left alone.
    ///
    /// `sink` gets every event, from another thread, and returns whether it
    /// still wants them.
    pub fn start(
        session_id: Option<String>,
        sink: impl Fn(Event) -> bool + Send + Sync + 'static,
    ) -> Service {
        Service::spawn(None, session_id, Arc::new(sink))
    }

    /// Starts on buses of the caller's
    pub fn start_on(
        session_bus: Connection,
        system_bus: Connection,
        session_id: Option<String>,
        sink: impl Fn(Event) -> bool + Send + Sync + 'static,
    ) -> Service {
        Service::spawn(Some((session_bus, system_bus)), session_id, Arc::new(sink))
    }

    fn spawn(
        buses: Option<(Connection, Connection)>,
        session_id: Option<String>,
        sink: Arc<Sink>,
    ) -> Service {
        let (commands, receiver) = async_channel::unbounded();
        let spawned = thread::Builder::new()
            .name("fluo-session-client".into())
            .spawn(move || {
                zbus::block_on(async {
                    let (session_bus, system_bus) = match buses {
                        Some(buses) => buses,
                        None => match connect().await {
                            Ok(buses) => buses,
                            Err(error) => {
                                eprintln!("fluo-session-client: cannot reach D-Bus: {error}");
                                return;
                            }
                        },
                    };
                    if let Err(error) =
                        run(session_bus, system_bus, session_id, receiver, sink).await
                    {
                        eprintln!("fluo-session-client: {error}");
                    }
                })
            });
        if let Err(error) = spawned {
            eprintln!("fluo-session-client: cannot start a thread: {error}");
        }
        Service { commands }
    }

    /// Asks fluo-session to end the session. Returns false when the service is
    /// not running.
    pub fn logout(&self) -> bool {
        self.send(Command::Logout)
    }

    /// Asks fluo-session to end the session, whatever applications hold back
    pub fn force_logout(&self) -> bool {
        self.send(Command::ForceLogout)
    }

    /// Looks again at who keeps the system from sleeping. Without a login
    /// session, there is no looking.
    pub fn refresh_sleep_blockers(&self) -> bool {
        self.send(Command::RefreshSleepBlockers)
    }

    /// Asks fluo-session to start an application, which is reported as
    /// [`Event::LaunchFailed`] if it cannot
    pub fn launch_application(&self, app_id: &str, uris: &[String]) -> bool {
        self.send(Command::LaunchApplication {
            app_id: app_id.to_owned(),
            uris: uris.to_vec(),
        })
    }

    pub fn launch_action(&self, app_id: &str, action: &str) -> bool {
        self.send(Command::LaunchAction {
            app_id: app_id.to_owned(),
            action: action.to_owned(),
        })
    }

    /// Tells logind whether the screen is locked
    pub fn set_locked_hint(&self, locked: bool) -> bool {
        self.send(Command::SetLockedHint(locked))
    }

    fn send(&self, command: Command) -> bool {
        self.commands.try_send(command).is_ok()
    }
}

async fn connect() -> zbus::Result<(Connection, Connection)> {
    Ok((Connection::session().await?, Connection::system().await?))
}

enum Input {
    Command(Command),
    Closed,
    Owner(fdo::NameOwnerChanged),
    InhibitorsChanged,
    LogoutBlocked,
}

struct Worker {
    session_bus: Connection,
    sink: Arc<Sink>,
    /// Without a login session, there is nothing to tell logind
    lock: Option<ScreenLock>,
    /// logind, with a login session
    logind: Option<ManagerProxy<'static>>,
    logout_blockers: Vec<Blocker>,
    switch_user_blockers: Vec<Blocker>,
    sleep_blockers: Vec<Blocker>,
    listening: bool,
}

async fn run(
    session_bus: Connection,
    system_bus: Connection,
    session_id: Option<String>,
    commands: Receiver<Command>,
    sink: Arc<Sink>,
) -> zbus::Result<()> {
    let dbus = fdo::DBusProxy::new(&session_bus).await?;
    let manager = SessionManagerProxy::builder(&session_bus)
        .cache_properties(CacheProperties::No)
        .build()
        .await?;
    let mut inputs = stream::select_all([
        commands
            .map(Input::Command)
            .chain(stream::once(async { Input::Closed }))
            .boxed_local(),
        dbus.receive_name_owner_changed()
            .await?
            .map(Input::Owner)
            .boxed_local(),
        manager
            .receive_inhibitors_changed()
            .await?
            .map(|_| Input::InhibitorsChanged)
            .boxed_local(),
        manager
            .receive_logout_blocked()
            .await?
            .map(|_| Input::LogoutBlocked)
            .boxed_local(),
    ]);

    let mut worker = Worker {
        session_bus: session_bus.clone(),
        sink: sink.clone(),
        lock: None,
        logind: None,
        logout_blockers: Vec::new(),
        switch_user_blockers: Vec::new(),
        sleep_blockers: Vec::new(),
        listening: true,
    };

    // The watcher only reports changes, so ask once
    for name in [MANAGER_NAME, LAUNCHER_NAME] {
        if let Ok(owned) = dbus.name_has_owner(BusName::try_from(name)?).await {
            worker.name_owned(name, owned).await;
        }
    }

    if let Some(id) = session_id.as_deref() {
        worker.logind = ManagerProxy::new(&system_bus).await.ok();
        let requests = move |request| {
            sink(match request {
                Request::Lock => Event::LockRequested,
                Request::Unlock => Event::UnlockRequested,
            })
        };
        match ScreenLock::follow(&system_bus, id, requests).await {
            Ok(lock) => {
                worker.lock = Some(lock);
                worker.emit(Event::LoginAvailable(true));
            }
            Err(error) => eprintln!("No login session {id} in logind: {error}"),
        }
    }

    while let Some(input) = inputs.next().await {
        match input {
            Input::Closed => break,
            Input::Command(Command::RefreshSleepBlockers) => {
                worker.refresh_sleep_blockers().await;
            }
            Input::Command(command) => worker.command(command),
            Input::Owner(signal) => {
                if let Ok(args) = signal.args() {
                    let owned = args.new_owner().is_some();
                    worker.name_owned(args.name().as_str(), owned).await;
                }
            }
            Input::InhibitorsChanged => worker.refresh_inhibitors(true).await,
            Input::LogoutBlocked => {
                // The signals that say why may still be on their way
                worker.refresh_inhibitors(true).await;
                worker.emit(Event::LogoutBlocked);
            }
        }
        if !worker.listening {
            break;
        }
    }
    Ok(())
}

impl Worker {
    async fn name_owned(&mut self, name: &str, owned: bool) {
        match name {
            MANAGER_NAME => {
                self.emit(Event::CanLogout(owned));
                self.refresh_inhibitors(owned).await;
            }
            LAUNCHER_NAME => self.emit(Event::CanLaunch(owned)),
            _ => {}
        }
    }

    /// Asks fluo-session, when it runs, who holds back logging out and
    /// switching users
    async fn refresh_inhibitors(&mut self, running: bool) {
        const LOGOUT: u32 = 1;
        const USER_SWITCH: u32 = 2;
        let mut held = Vec::new();
        if running {
            let asked = async {
                SessionManagerProxy::builder(&self.session_bus)
                    .cache_properties(CacheProperties::No)
                    .build()
                    .await?
                    .list_inhibitors()
                    .await
            };
            match asked.await {
                Ok(inhibitors) => held = inhibitors,
                Err(error) => eprintln!("Could not list inhibitors: {}", description(&error)),
            }
        }
        let holding = |flag: u32| -> Vec<Blocker> {
            held.iter()
                .filter(|(.., flags)| flags & flag != 0)
                .map(|(who, why, _)| Blocker {
                    who: who.clone(),
                    why: why.clone(),
                })
                .collect()
        };
        let (logout, switch_user) = (holding(LOGOUT), holding(USER_SWITCH));
        if logout != self.logout_blockers {
            self.logout_blockers.clone_from(&logout);
            self.emit(Event::LogoutBlockers(logout));
        }
        if switch_user != self.switch_user_blockers {
            self.switch_user_blockers.clone_from(&switch_user);
            self.emit(Event::SwitchUserBlockers(switch_user));
        }
    }

    async fn refresh_sleep_blockers(&mut self) {
        let Some(logind) = &self.logind else {
            return;
        };
        match sleep_blockers(logind).await {
            Ok(blockers) if blockers != self.sleep_blockers => {
                self.sleep_blockers.clone_from(&blockers);
                self.emit(Event::SleepBlockers(blockers));
            }
            Ok(_) => {}
            Err(error) => eprintln!("Could not list inhibitors: {}", description(&error)),
        }
    }

    fn command(&mut self, command: Command) {
        match command {
            Command::SetLockedHint(locked) => {
                if let Some(lock) = &self.lock {
                    lock.set_locked_hint(locked);
                }
            }
            Command::Logout => self.log_out(false),
            Command::ForceLogout => self.log_out(true),
            // Waited for by the caller
            Command::RefreshSleepBlockers => {}
            Command::LaunchApplication { app_id, uris } => {
                let connection = self.session_bus.clone();
                self.spawn(async move {
                    let uris: Vec<&str> = uris.iter().map(String::as_str).collect();
                    let result = async {
                        LauncherProxy::new(&connection)
                            .await?
                            .launch_application(&app_id, &uris)
                            .await
                    }
                    .await;
                    launch_failed(app_id, result)
                });
            }
            Command::LaunchAction { app_id, action } => {
                let connection = self.session_bus.clone();
                self.spawn(async move {
                    let result = async {
                        LauncherProxy::new(&connection)
                            .await?
                            .launch_action(&app_id, &action)
                            .await
                    }
                    .await;
                    launch_failed(app_id, result)
                });
            }
        }
    }

    fn log_out(&self, force: bool) {
        let connection = self.session_bus.clone();
        self.spawn(async move {
            let result = async {
                let manager = SessionManagerProxy::new(&connection).await?;
                if force {
                    manager.force_logout().await
                } else {
                    manager.logout().await
                }
            }
            .await;
            if let Err(error) = result {
                eprintln!("Could not log out: {}", description(&error));
            }
            None
        });
    }

    /// Runs a call without waiting for it, and reports its failure if it has one
    fn spawn(&self, call: impl Future<Output = Option<Event>> + Send + 'static) {
        let sink = self.sink.clone();
        self.session_bus
            .executor()
            .spawn(
                async move {
                    if let Some(event) = call.await {
                        sink(event);
                    }
                },
                "fluo-session-client call",
            )
            .detach();
    }

    fn emit(&mut self, event: Event) {
        if self.listening {
            self.listening = (self.sink)(event);
        }
    }
}

fn launch_failed(app_id: String, result: zbus::Result<()>) -> Option<Event> {
    let error = result.err()?;
    let message = description(&error);
    eprintln!("Could not start {app_id}: {message}");
    Some(Event::LaunchFailed { app_id, message })
}

/// What the other side said went wrong
fn description(error: &zbus::Error) -> String {
    match error {
        zbus::Error::MethodError(_, description, _) => {
            description.clone().unwrap_or_else(|| error.to_string())
        }
        zbus::Error::FDO(error) => error
            .description()
            .map_or_else(|| error.to_string(), str::to_owned),
        other => other.to_string(),
    }
}
