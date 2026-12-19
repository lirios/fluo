// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! Brings the session up, runs it, and takes it down in reverse order.

use std::{
    collections::HashMap,
    ffi::OsString,
    io,
    os::unix::process::ExitStatusExt,
    path::PathBuf,
    process::{ExitCode, ExitStatus},
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use tokio::{
    signal::unix::{Signal, SignalKind, signal},
    sync::mpsc,
};
use zbus::{
    Connection, connection,
    fdo::{self, RequestNameFlags, RequestNameReply},
    names::WellKnownName,
};

use crate::{
    autostart, battery, compositor,
    environment::{Environment, SESSION_VARIABLES},
    launcher::{self, Launcher},
    locale::Locale,
    logind::Logind,
    manager::{self, Clients, Manager},
    powermanagement,
    process::Kind,
    screensaver,
    systemd::{self, Systemd},
};

const READY_TIMEOUT: Duration = Duration::from_secs(30);
pub(crate) const STOP_TIMEOUT: Duration = Duration::from_secs(5);
const JOB_TIMEOUT: Duration = Duration::from_secs(10);
// Applications have a second to answer the portal, which then answers the
// session. logind delays a shutdown for 5 seconds by default.
const QUERY_END_TIMEOUT: Duration = Duration::from_secs(2);

pub(crate) struct Options {
    pub(crate) no_systemd: bool,
    /// Running inside another desktop
    pub(crate) nested: bool,
    /// The bus is the one dbus-run-session started for this session
    pub(crate) private_bus: bool,
    pub(crate) compositor_args: Vec<OsString>,
}

pub(crate) enum Event {
    /// Logging out, which applications may hold back
    Logout,
    ForceLogout,
    SystemShutdown,
    TargetStopped,
}

/// What the D-Bus interfaces share with the session
pub(crate) struct State {
    env: Mutex<Environment>,
    ready: AtomicBool,
    systemd: Mutex<Option<Systemd>>,
    pub(crate) groups: crate::process::Groups,
    /// This program, which waits in front of applications until they are in their scope
    pub(crate) exe: PathBuf,
}

impl State {
    fn new(env: Environment) -> Self {
        Self {
            env: Mutex::new(env),
            ready: AtomicBool::new(false),
            systemd: Mutex::default(),
            groups: Default::default(),
            exe: std::env::current_exe().unwrap_or_else(|_| "fluo-session".into()),
        }
    }

    fn lock_env(&self) -> MutexGuard<'_, Environment> {
        self.env.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(crate) fn env(&self) -> Environment {
        self.lock_env().clone()
    }

    /// The environment for applications, once the compositor accepts them
    pub(crate) fn ready_env(&self) -> Option<Environment> {
        self.ready.load(Ordering::Acquire).then(|| self.env())
    }

    pub(crate) fn systemd(&self) -> Option<Systemd> {
        self.systemd
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    fn set_systemd(&self, systemd: Option<Systemd>) {
        *self.systemd.lock().unwrap_or_else(|e| e.into_inner()) = systemd;
    }
}

enum Outcome {
    /// Logout, a signal or the system shutting down
    Stop,
    /// systemd is taking the graphical session down already
    TargetStopped,
    Compositor(io::Result<ExitStatus>),
    Failed(String),
}

/// The signals that end what runs
pub(crate) struct Signals(Signal, Signal, Signal);

impl Signals {
    pub(crate) fn new() -> io::Result<Self> {
        Ok(Self(
            signal(SignalKind::terminate())?,
            signal(SignalKind::interrupt())?,
            signal(SignalKind::hangup())?,
        ))
    }

    pub(crate) async fn recv(&mut self) {
        tokio::select! {
            _ = self.0.recv() => {}
            _ = self.1.recv() => {}
            _ = self.2.recv() => {}
        }
    }
}

pub(crate) async fn run(mut env: Environment, options: Options) -> ExitCode {
    println!("Fluo session {}", env!("CARGO_PKG_VERSION"));
    let (events_tx, mut events) = mpsc::unbounded_channel();
    let (locale_tx, mut locale_changes) = mpsc::unbounded_channel();

    let locale = Locale::load(locale_tx).await;
    locale.apply(&mut env);
    let state = Arc::new(State::new(env));

    let mut signals = match Signals::new() {
        Ok(signals) => signals,
        Err(error) => return fail(format!("could not watch signals: {error}")),
    };
    let clients = Arc::new(Clients::default());
    let bus = match connect(&state, events_tx.clone(), clients.clone()).await {
        Ok(bus) => bus,
        Err(error) => return fail(error),
    };

    let mut logind = if options.nested {
        println!("Running inside another desktop, leaving its login session alone");
        None
    } else {
        match Logind::connect(state.env().get_str("XDG_SESSION_ID")).await {
            Ok(logind) => Some(logind),
            Err(error) => {
                eprintln!("Running without a login session: {error}");
                None
            }
        }
    };
    if let Some(logind) = &mut logind {
        if logind.login.found_by_pid {
            state.lock_env().set("XDG_SESSION_ID", &logind.login.id);
        }
        logind.start().await;
        logind.watch_shutdown(events_tx.clone()).await;
    }
    if let Err(error) = screensaver::serve(&bus, logind.as_ref()).await {
        eprintln!("Could not provide {}: {error}", screensaver::NAME);
    }
    if let Err(error) = powermanagement::serve(&bus, logind.as_ref()).await {
        eprintln!("Could not provide {}: {error}", powermanagement::INTERFACE);
    }
    // The desktop Fluo runs in warns already
    if !options.nested {
        tokio::spawn(battery::watch(bus.clone()));
    }

    let (mut compositor, mut compositor_vars) =
        match compositor::spawn(&state.env(), &options.compositor_args) {
            Ok(compositor) => compositor,
            Err(error) => {
                release(&mut logind);
                return fail(error.to_string());
            }
        };

    // The compositor first, then everything that needs it
    let mut outcome = None;
    // Whether the clients were asked already, and nothing is in the way
    let mut asked = false;
    let mut display_from_compositor = false;
    // Closed without telling: wait for the compositor to exit, or the deadline
    let mut pipe_closed = false;
    let deadline = tokio::time::sleep(READY_TIMEOUT);
    tokio::pin!(deadline);
    loop {
        tokio::select! {
            var = compositor_vars.recv(), if !pipe_closed => match var {
                Some((name, value)) => {
                    display_from_compositor |= name == "DISPLAY";
                    state.lock_env().set(&name, &value);
                    if name == "WAYLAND_DISPLAY" {
                        println!("The compositor is ready on {value}");
                        break;
                    }
                }
                None => pipe_closed = true,
            },
            status = compositor.wait() => {
                // Even a clean exit is a failure before clients could connect
                let error = match status {
                    Ok(status) => format!("the compositor exited before it was ready: {status}"),
                    Err(error) => format!("could not wait for the compositor: {error}"),
                };
                outcome = Some(Outcome::Failed(error));
                break;
            }
            _ = &mut deadline => {
                outcome = Some(Outcome::Failed("the compositor did not start in time".into()));
                break;
            }
            _ = signals.recv() => {
                outcome = Some(Outcome::Stop);
                break;
            }
            Some(_) = events.recv() => {
                outcome = Some(Outcome::Stop);
                break;
            }
        }
    }

    if outcome.is_none() {
        if !display_from_compositor {
            // Clients of the parent display would end up there
            state.lock_env().remove("DISPLAY");
        }
        state.ready.store(true, Ordering::Release);
        publish(&bus, &state).await;
        start_applications(&options, &bus, &state, events_tx.clone()).await;

        outcome = Some(loop {
            tokio::select! {
                status = compositor.wait() => break Outcome::Compositor(status),
                _ = signals.recv() => break Outcome::Stop,
                Some(event) = events.recv() => {
                    match event {
                        Event::Logout => {
                            println!("Logging out");
                            let cut_short =
                                query_end(&bus, &clients, &mut signals, &mut compositor).await;
                            if !cut_short && clients.inhibits_logout() {
                                println!("An application holds back the logout");
                                manager::announce(&bus, manager::RUNNING).await;
                                manager::announce_blocked(&bus).await;
                                continue;
                            }
                            asked = true;
                        }
                        Event::ForceLogout => println!("Logging out"),
                        Event::SystemShutdown => println!("The system is shutting down"),
                        Event::TargetStopped => {
                            println!("{} stopped", systemd::SESSION_TARGET);
                            break Outcome::TargetStopped;
                        }
                    }
                    break Outcome::Stop;
                }
                Some((name, value)) = compositor_vars.recv() => {
                    state.lock_env().set(&name, &value);
                    publish(&bus, &state).await;
                }
                Some(()) = locale_changes.recv() => {
                    locale.apply(&mut state.lock_env());
                    publish(&bus, &state).await;
                }
            }
        });
    }

    let outcome = outcome.unwrap_or(Outcome::Stop);
    if matches!(outcome, Outcome::Stop) && !asked {
        query_end(&bus, &clients, &mut signals, &mut compositor).await;
    }
    manager::announce(&bus, manager::ENDING).await;
    println!("Closing the session");
    stop_applications(&state).await;
    compositor.terminate(STOP_TIMEOUT).await;
    release(&mut logind);
    println!("Bye");

    match outcome {
        Outcome::Stop | Outcome::TargetStopped => ExitCode::SUCCESS,
        Outcome::Compositor(Ok(status)) => {
            eprintln!("The compositor exited: {status}");
            exit_code(status)
        }
        Outcome::Compositor(Err(error)) => {
            fail(format!("could not wait for the compositor: {error}"))
        }
        Outcome::Failed(error) => fail(error),
    }
}

pub(crate) fn fail(error: impl std::fmt::Display) -> ExitCode {
    eprintln!("fluo-session: {error}");
    ExitCode::FAILURE
}

fn release(logind: &mut Option<Logind>) {
    if let Some(logind) = logind {
        logind.release();
    }
}

/// Tells the clients the session is about to end, and gives them a moment to
/// save before it does. Another signal, or the compositor exiting, cuts it
/// short, and then it returns true: the session ends whatever holds it back.
async fn query_end(
    bus: &Connection,
    clients: &Clients,
    signals: &mut Signals,
    compositor: &mut compositor::Compositor,
) -> bool {
    clients.ask();
    manager::announce(bus, manager::QUERY_END).await;
    tokio::select! {
        _ = clients.answered() => false,
        _ = tokio::time::sleep(QUERY_END_TIMEOUT) => {
            eprintln!("Not waiting longer for the clients to answer");
            false
        }
        _ = signals.recv() => true,
        _ = compositor.wait() => true,
    }
}

/// The session bus, with the session's names and the interfaces behind them
async fn connect(
    state: &Arc<State>,
    events: mpsc::UnboundedSender<Event>,
    clients: Arc<Clients>,
) -> Result<Connection, String> {
    let bus = async {
        let bus = connection::Builder::session()?
            // Method calls run in this runtime, where they can start processes
            .internal_executor(false)
            .serve_at(
                manager::PATH,
                Manager {
                    events,
                    clients: clients.clone(),
                },
            )?
            .serve_at(
                launcher::PATH,
                Launcher {
                    state: state.clone(),
                },
            )?
            .build()
            .await?;
        let executor = bus.clone();
        tokio::spawn(async move {
            loop {
                executor.executor().tick().await;
            }
        });
        tokio::spawn(manager::forget_when_gone(bus.clone(), clients));
        Ok::<_, zbus::Error>(bus)
    };
    let bus = bus
        .await
        .map_err(|error| format!("could not connect to the session bus: {error}"))?;
    for name in [manager::NAME, launcher::NAME] {
        let well_known = WellKnownName::try_from(name).map_err(|error| error.to_string())?;
        match bus
            .request_name_with_flags(well_known, RequestNameFlags::DoNotQueue.into())
            .await
        {
            Ok(RequestNameReply::PrimaryOwner | RequestNameReply::AlreadyOwner) => {}
            Ok(_) | Err(zbus::Error::NameTaken) => {
                return Err(format!("{name} is taken, is another Fluo session running?"));
            }
            Err(error) => return Err(format!("could not own {name}: {error}")),
        }
    }
    Ok(bus)
}

/// Tells D-Bus activation, and systemd if the session uses it, about the environment
async fn publish(bus: &Connection, state: &State) {
    let vars = state.env().upload();
    let mut map: HashMap<&str, &str> = vars
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect();
    // The bus cannot unset variables, and its own environment may still name
    // the display of the desktop Fluo runs in: empty means none
    map.entry("DISPLAY").or_insert("");
    let update = async {
        fdo::DBusProxy::new(bus)
            .await?
            .update_activation_environment(map)
            .await
    };
    if let Err(error) = update.await {
        eprintln!("Could not update the activation environment: {error}");
    }
    if let Some(systemd) = state.systemd()
        && let Err(error) = systemd.set_environment(&vars).await
    {
        eprintln!("Could not update the systemd environment: {error}");
    }
}

/// Starts the graphical session under systemd, or the autostart entries without it
async fn start_applications(
    options: &Options,
    bus: &Connection,
    state: &Arc<State>,
    events: mpsc::UnboundedSender<Event>,
) {
    let systemd = if options.no_systemd {
        Err("--no-systemd was given".to_owned())
    } else if options.private_bus {
        Err("the session has a D-Bus bus of its own".to_owned())
    } else {
        Systemd::detect(bus).await
    };
    let systemd = match systemd {
        Ok(systemd) => systemd,
        Err(reason) => {
            println!("Not using systemd: {reason}");
            autostart::start(state).await;
            return;
        }
    };
    if let Err(error) = systemd.set_environment(&state.env().upload()).await {
        eprintln!("Could not update the systemd environment: {error}");
    }
    if let Err(error) = systemd
        .start_unit(systemd::SESSION_TARGET, "replace", JOB_TIMEOUT)
        .await
    {
        eprintln!("Not using systemd: {error}");
        autostart::start(state).await;
        return;
    }
    println!("Started {}", systemd::SESSION_TARGET);
    state.set_systemd(Some(systemd.clone()));
    tokio::spawn(async move {
        systemd.wait_until_stopped(systemd::SESSION_TARGET).await;
        let _ = events.send(Event::TargetStopped);
    });
}

/// Stops the applications before the compositor, so they can still save
async fn stop_applications(state: &State) {
    match state.systemd() {
        Some(systemd) => {
            if let Err(error) = systemd
                .start_unit(
                    systemd::SHUTDOWN_TARGET,
                    "replace-irreversibly",
                    JOB_TIMEOUT,
                )
                .await
            {
                eprintln!("{error}");
            }
            let mut names: Vec<&str> = SESSION_VARIABLES.iter().map(|(name, _)| *name).collect();
            names.extend(["WAYLAND_DISPLAY", "DISPLAY"]);
            names.extend(state.env().introduced());
            if let Err(error) = systemd.unset_environment(&names).await {
                eprintln!("Could not clean up the systemd environment: {error}");
            }
        }
        None => {
            state.groups.terminate(Kind::Launched, STOP_TIMEOUT).await;
            state.groups.terminate(Kind::Autostart, STOP_TIMEOUT).await;
        }
    }
}

pub(crate) fn exit_code(status: ExitStatus) -> ExitCode {
    match (status.code(), status.signal()) {
        (Some(code), _) => ExitCode::from(code as u8),
        (None, Some(signal)) => ExitCode::from(128u8.saturating_add(signal as u8)),
        _ => ExitCode::FAILURE,
    }
}
