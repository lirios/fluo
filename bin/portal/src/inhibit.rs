// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! `org.freedesktop.impl.portal.Inhibit`: keeps the system awake for an
//! application, with logind inhibitor locks, holds back logging out through
//! fluo-session, and tells it when the screen is locked or the session is
//! about to end.
//!
//! Each call exports an `org.freedesktop.impl.portal.Request` at its handle,
//! and what it holds back lasts until `Close` is called on it, or until the
//! caller, xdg-desktop-portal, leaves the bus.
//!
//! Before it ends, fluo-session asks the backend, which asks the monitors
//! (`CreateMonitor`) and answers once each of them has, with
//! `QueryEndResponse`. An application that holds back logging out then calls
//! off a logout.

use std::{
    collections::{HashMap, HashSet},
    env,
    sync::{Arc, Mutex, MutexGuard},
};

use fluo_logind::{
    AUTO_SESSION, Inhibitor, Login, ManagerProxy, Mode, SessionProxy, What, inhibit,
    inhibit_weakly, system_manager,
};
use futures_util::{StreamExt, stream};
use tokio::sync::OnceCell;
use zbus::{
    Connection, ObjectServer, fdo, interface,
    message::Header,
    names::{BusName, OwnedUniqueName, UniqueName},
    object_server::{ResponseDispatchNotifier, SignalEmitter},
    proxy::{CacheProperties, OwnerChangedStream},
    zvariant::{ObjectPath, OwnedObjectPath, Value},
};

use crate::{
    frontend,
    portal::{Error, Options, OptionsExt, PATH, SUCCESS},
};

// Flags of Inhibit(); fluo-session takes those for logging out and switching
// users, and logind the others
const LOGOUT: u32 = 1;
const USER_SWITCH: u32 = 2;
const SUSPEND: u32 = 4;
const IDLE: u32 = 8;

// `session-state` of `StateChanged`, also the states of fluo-session
const RUNNING: u32 = 1;
const QUERY_END: u32 = 2;

#[zbus::proxy(
    interface = "io.liri.Fluo.SessionManager",
    default_service = "io.liri.Fluo.SessionManager",
    default_path = "/io/liri/Fluo/SessionManager",
    gen_blocking = false
)]
trait SessionManager {
    fn register_client(&self) -> zbus::Result<()>;

    fn query_end_response(&self) -> zbus::Result<()>;

    fn inhibit(&self, app_id: &str, reason: &str, flags: u32) -> zbus::Result<u32>;

    fn uninhibit(&self, cookie: u32) -> zbus::Result<()>;

    #[zbus(signal)]
    fn session_state_changed(&self, state: u32) -> zbus::Result<()>;
}

/// What the monitors are told, and what they owe an answer to
pub(crate) struct Status {
    locked: bool,
    session_state: u32,
    /// The monitors fluo-session waits for, while it asks
    waiting: Option<HashSet<OwnedObjectPath>>,
}

impl Default for Status {
    fn default() -> Self {
        Self {
            locked: false,
            session_state: RUNNING,
            waiting: None,
        }
    }
}

impl Status {
    /// True when `monitor` was the last one waited for, or when there is none
    fn answered(&mut self, monitor: Option<&OwnedObjectPath>) -> bool {
        let Some(waiting) = &mut self.waiting else {
            return false;
        };
        if let Some(monitor) = monitor {
            waiting.remove(monitor);
        }
        let done = waiting.is_empty();
        if done {
            self.waiting = None;
        }
        done
    }
}

pub(crate) type SharedStatus = Arc<Mutex<Status>>;

fn status(status: &SharedStatus) -> MutexGuard<'_, Status> {
    status.lock().unwrap_or_else(|error| error.into_inner())
}

/// The open requests, or the monitors, and who asked for them
pub(crate) type Requests = Arc<Mutex<HashMap<OwnedObjectPath, OwnedUniqueName>>>;

fn lock(requests: &Requests) -> MutexGuard<'_, HashMap<OwnedObjectPath, OwnedUniqueName>> {
    requests.lock().unwrap_or_else(|error| error.into_inner())
}

#[derive(Default)]
pub(crate) struct Inhibit {
    logind: OnceCell<ManagerProxy<'static>>,
    requests: Requests,
    monitors: Requests,
    status: SharedStatus,
    /// The login session, followed once there is a monitor. None when logind
    /// does not say which it is.
    session: OnceCell<Option<SessionProxy<'static>>>,
    /// Set once fluo-session is followed, when there is a monitor
    manager: OnceCell<()>,
}

impl Inhibit {
    /// The open requests, for [`release_when_gone`]
    pub(crate) fn requests(&self) -> Requests {
        self.requests.clone()
    }

    /// The open monitors, for [`release_when_gone`]
    pub(crate) fn monitors(&self) -> Requests {
        self.monitors.clone()
    }

    /// What the monitors are told, for [`release_when_gone`]
    pub(crate) fn status(&self) -> SharedStatus {
        self.status.clone()
    }

    /// Registers with fluo-session, and starts the task that tells the monitors
    /// what it is up to
    async fn follow_manager(&self, connection: &Connection) {
        let follow = || async {
            let manager = SessionManagerProxy::builder(connection)
                .cache_properties(CacheProperties::No)
                .build()
                .await?;
            let states = manager.receive_session_state_changed().await?;
            let owners = manager.inner().receive_owner_changed().await?;
            register(&manager).await;
            let follow = follow_session(
                connection.clone(),
                manager,
                states,
                owners,
                self.monitors.clone(),
                self.status.clone(),
            );
            connection
                .executor()
                .spawn(follow, "follow the session")
                .detach();
            Ok::<_, zbus::Error>(())
        };
        if let Err(error) = self.manager.get_or_try_init(follow).await {
            eprintln!("Cannot tell monitors when the session ends: {error}");
        }
    }

    /// The login session, and the task that tells the monitors when its screen
    /// is locked or unlocked
    async fn session(&self, connection: &Connection) -> Option<&SessionProxy<'static>> {
        let find = || async {
            let session = match find_session().await {
                Ok(session) => session,
                Err(error) => {
                    eprintln!("Cannot tell monitors whether the screen is locked: {error}");
                    return None;
                }
            };
            status(&self.status).locked = session.locked_hint().await.unwrap_or(false);
            // Methods run on zbus's executor, not on Tokio's
            let follow = follow_lock(
                connection.clone(),
                session.clone(),
                self.monitors.clone(),
                self.status.clone(),
            );
            connection
                .executor()
                .spawn(follow, "follow the lock")
                .detach();
            Some(session)
        };
        self.session.get_or_init(find).await.as_ref()
    }

    async fn logind(&self) -> zbus::Result<&ManagerProxy<'static>> {
        self.logind.get_or_try_init(system_manager).await
    }

    /// The locks of logind that `flags` ask for. Idle locks count against
    /// everyone; sleep locks leave the user free to suspend.
    async fn locks(&self, flags: u32, who: &str, why: &str) -> zbus::Result<Vec<Inhibitor>> {
        let mut locks = Vec::new();
        if flags & IDLE != 0 {
            let manager = self.logind().await?;
            locks.push(inhibit(manager, What::IDLE, who, why, Mode::Block).await?);
        }
        if flags & SUSPEND != 0 {
            let manager = self.logind().await?;
            locks.push(inhibit_weakly(manager, What::SLEEP, who, why).await?);
        }
        Ok(locks)
    }
}

/// Holds back logging out or switching users, if fluo-session runs
async fn inhibit_session(
    connection: &Connection,
    app_id: &str,
    reason: &str,
    flags: u32,
) -> Option<u32> {
    let asked = async {
        SessionManagerProxy::builder(connection)
            .cache_properties(CacheProperties::No)
            .build()
            .await?
            .inhibit(app_id, reason, flags)
            .await
    };
    asked
        .await
        .inspect_err(|error| eprintln!("Cannot hold back the end of the session: {error}"))
        .ok()
}

async fn uninhibit_session(connection: &Connection, cookie: Option<u32>) {
    let Some(cookie) = cookie else {
        return;
    };
    let asked = async {
        SessionManagerProxy::builder(connection)
            .cache_properties(CacheProperties::No)
            .build()
            .await?
            .uninhibit(cookie)
            .await
    };
    if let Err(error) = asked.await {
        eprintln!("Could not stop holding back the end of the session: {error}");
    }
}

#[interface(name = "org.freedesktop.impl.portal.Inhibit")]
impl Inhibit {
    #[allow(clippy::too_many_arguments)]
    async fn inhibit(
        &self,
        #[zbus(connection)] connection: &Connection,
        #[zbus(header)] header: Header<'_>,
        #[zbus(object_server)] server: &ObjectServer,
        handle: ObjectPath<'_>,
        app_id: &str,
        _window: &str,
        flags: u32,
        options: Options,
    ) -> Result<(), Error> {
        frontend::check(connection, &header).await?;
        let owner: OwnedUniqueName = header
            .sender()
            .ok_or_else(|| Error::Failed("the caller has no name".into()))?
            .to_owned()
            .into();
        let who = if app_id.is_empty() {
            "Unknown application"
        } else {
            app_id
        };
        let why = options
            .string("reason")
            .filter(|reason| !reason.is_empty())
            .unwrap_or("Asked by the application");
        // First, so that it comes before the answer to a query end
        let held = flags & (LOGOUT | USER_SWITCH);
        let cookie = if held == 0 {
            None
        } else {
            inhibit_session(connection, who, why, held).await
        };
        let locks = match self.locks(flags, who, why).await {
            Ok(locks) => locks,
            Err(error) => {
                uninhibit_session(connection, cookie).await;
                return Err(error.into());
            }
        };
        let path = OwnedObjectPath::from(handle.to_owned());
        let request = Request {
            held: Mutex::new(Held { locks, cookie }),
            requests: self.requests.clone(),
        };
        if !server.at(&path, request).await? {
            uninhibit_session(connection, cookie).await;
            return Err(Error::Failed(format!("{path} is in use")));
        }
        lock(&self.requests).insert(path, owner);
        Ok(())
    }

    /// Reports the state of the session on `session_handle` from now on
    #[allow(clippy::too_many_arguments)]
    async fn create_monitor(
        &self,
        #[zbus(connection)] connection: &Connection,
        #[zbus(header)] header: Header<'_>,
        #[zbus(object_server)] server: &ObjectServer,
        _handle: ObjectPath<'_>,
        session_handle: ObjectPath<'_>,
        _app_id: &str,
        _window: &str,
    ) -> Result<ResponseDispatchNotifier<u32>, Error> {
        frontend::check(connection, &header).await?;
        let owner: OwnedUniqueName = header
            .sender()
            .ok_or_else(|| Error::Failed("the caller has no name".into()))?
            .to_owned()
            .into();
        self.session(connection).await;
        self.follow_manager(connection).await;
        let path = OwnedObjectPath::from(session_handle.to_owned());
        let monitor = Monitor {
            monitors: self.monitors.clone(),
            status: self.status.clone(),
        };
        if !server.at(&path, monitor).await? {
            return Err(Error::Failed(format!("{path} is in use")));
        }
        lock(&self.monitors).insert(path.clone(), owner);

        // xdg-desktop-portal knows the session once it has the reply, so the
        // first state goes after it
        let (reply, sent) = ResponseDispatchNotifier::new(SUCCESS);
        let announced = connection.clone();
        let current = self.status.clone();
        let first = async move {
            sent.await;
            announce(&announced, &path, &current).await;
        };
        connection
            .executor()
            .spawn(first, "announce the state")
            .detach();
        Ok(reply)
    }

    /// The monitor at `session_handle` is ready for the session to end
    async fn query_end_response(
        &self,
        #[zbus(connection)] connection: &Connection,
        #[zbus(header)] header: Header<'_>,
        session_handle: ObjectPath<'_>,
    ) -> Result<(), Error> {
        frontend::check(connection, &header).await?;
        let path = OwnedObjectPath::from(session_handle.to_owned());
        answered(connection, &self.status, &path).await;
        Ok(())
    }

    #[zbus(signal)]
    async fn state_changed(
        emitter: &SignalEmitter<'_>,
        session_handle: &ObjectPath<'_>,
        state: HashMap<&str, Value<'_>>,
    ) -> zbus::Result<()>;
}

/// The session logind names by `$XDG_SESSION_ID`. A service of the user
/// manager has none, and gets the one that logind shows for the user.
async fn find_session() -> zbus::Result<SessionProxy<'static>> {
    let system = Connection::system().await?;
    let id = match env::var("XDG_SESSION_ID") {
        Ok(id) if !id.is_empty() => id,
        _ => {
            SessionProxy::builder(&system)
                .path(AUTO_SESSION)?
                .cache_properties(CacheProperties::No)
                .build()
                .await?
                .id()
                .await?
        }
    };
    // Signals name the session by its own path
    Ok(Login::connect_on(&system, Some(&id)).await?.session)
}

/// Tells the monitor at `path` what the session is up to
async fn announce(connection: &Connection, path: &ObjectPath<'_>, current: &SharedStatus) {
    let (locked, session_state) = {
        let current = status(current);
        (current.locked, current.session_state)
    };
    let state = HashMap::from([
        ("screensaver-active", Value::from(locked)),
        ("session-state", Value::from(session_state)),
    ]);
    let emitted = async {
        let emitter = SignalEmitter::new(connection, PATH)?;
        Inhibit::state_changed(&emitter, path, state).await
    };
    if let Err(error) = emitted.await {
        eprintln!("Could not emit StateChanged: {error}");
    }
}

async fn announce_all(connection: &Connection, monitors: &Requests, current: &SharedStatus) {
    let paths: Vec<OwnedObjectPath> = lock(monitors).keys().cloned().collect();
    for path in paths {
        announce(connection, &path, current).await;
    }
}

/// Tells every monitor when the screen is locked or unlocked
async fn follow_lock(
    connection: Connection,
    session: SessionProxy<'static>,
    monitors: Requests,
    current: SharedStatus,
) {
    let mut changes = session.receive_locked_hint_changed().await;
    while let Some(change) = changes.next().await {
        let Ok(locked) = change.get().await else {
            continue;
        };
        // The first one is the value there is, which the monitors were told
        if std::mem::replace(&mut status(&current).locked, locked) != locked {
            announce_all(&connection, &monitors, &current).await;
        }
    }
}

async fn register(manager: &SessionManagerProxy<'_>) {
    // Without fluo-session there is nothing to be asked about
    if let Err(error) = manager.register_client().await {
        eprintln!("Could not register with fluo-session: {error}");
    }
}

/// Passes on to the monitors that the session is about to end, or ending
async fn follow_session(
    connection: Connection,
    manager: SessionManagerProxy<'static>,
    states: SessionStateChangedStream,
    owners: OwnerChangedStream<'static>,
    monitors: Requests,
    current: SharedStatus,
) {
    enum Change {
        State(SessionStateChanged),
        Owner(Option<UniqueName<'static>>),
    }
    let mut changes = stream::select(states.map(Change::State), owners.map(Change::Owner));
    while let Some(change) = changes.next().await {
        match change {
            Change::State(signal) => {
                let Ok(args) = signal.args() else {
                    continue;
                };
                let waiting =
                    (args.state == QUERY_END).then(|| lock(&monitors).keys().cloned().collect());
                let unasked = {
                    let mut current = status(&current);
                    current.session_state = args.state;
                    current.waiting = waiting;
                    current.answered(None)
                };
                // No monitor to wait for
                if unasked {
                    respond(&connection).await;
                }
                announce_all(&connection, &monitors, &current).await;
            }
            // Another session, which has to be told again
            Change::Owner(Some(_)) => {
                {
                    let mut current = status(&current);
                    current.session_state = RUNNING;
                    current.waiting = None;
                }
                register(&manager).await;
            }
            Change::Owner(None) => {}
        }
    }
}

/// Stops waiting for `monitor`, and answers fluo-session after the last one
async fn answered(connection: &Connection, current: &SharedStatus, monitor: &OwnedObjectPath) {
    let done = status(current).answered(Some(monitor));
    if done {
        respond(connection).await;
    }
}

async fn respond(connection: &Connection) {
    let answered = async {
        SessionManagerProxy::builder(connection)
            .cache_properties(CacheProperties::No)
            .build()
            .await?
            .query_end_response()
            .await
    };
    if let Err(error) = answered.await {
        eprintln!("Could not answer fluo-session: {error}");
    }
}

/// One monitor, until it is closed
struct Monitor {
    monitors: Requests,
    status: SharedStatus,
}

#[interface(name = "org.freedesktop.impl.portal.Session")]
impl Monitor {
    async fn close(
        &self,
        #[zbus(object_server)] server: &ObjectServer,
        #[zbus(connection)] connection: &Connection,
        #[zbus(header)] header: Header<'_>,
    ) -> Result<(), Error> {
        frontend::check(connection, &header).await?;
        if let Some(path) = header.path() {
            let path = OwnedObjectPath::from(path.to_owned());
            lock(&self.monitors).remove(&path);
            server.remove::<Monitor, _>(&path).await?;
            answered(connection, &self.status, &path).await;
        }
        Ok(())
    }

    #[zbus(signal)]
    async fn closed(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;

    #[zbus(property, name = "version")]
    fn version(&self) -> u32 {
        1
    }
}

/// What one request holds back
#[derive(Default)]
struct Held {
    /// Released when dropped
    locks: Vec<Inhibitor>,
    /// Of fluo-session's inhibitor
    cookie: Option<u32>,
}

/// One inhibition, until it is closed
struct Request {
    held: Mutex<Held>,
    requests: Requests,
}

impl Request {
    async fn release(&self, connection: &Connection) {
        let Held { locks, cookie } =
            std::mem::take(&mut *self.held.lock().unwrap_or_else(|error| error.into_inner()));
        drop(locks);
        uninhibit_session(connection, cookie).await;
    }
}

#[interface(name = "org.freedesktop.impl.portal.Request")]
impl Request {
    async fn close(
        &self,
        #[zbus(object_server)] server: &ObjectServer,
        #[zbus(connection)] connection: &Connection,
        #[zbus(header)] header: Header<'_>,
    ) -> Result<(), Error> {
        frontend::check(connection, &header).await?;
        self.release(connection).await;
        if let Some(path) = header.path() {
            let path = OwnedObjectPath::from(path.to_owned());
            lock(&self.requests).remove(&path);
            server.remove::<Request, _>(&path).await?;
        }
        Ok(())
    }
}

/// Releases the inhibitors and the monitors of callers that leave the bus
/// without closing them
pub(crate) async fn release_when_gone(
    connection: Connection,
    requests: Requests,
    monitors: Requests,
    status: SharedStatus,
) {
    let changes = async {
        fdo::DBusProxy::new(&connection)
            .await?
            .receive_name_owner_changed()
            .await
    };
    let mut changes = match changes.await {
        Ok(changes) => changes,
        Err(error) => {
            eprintln!("Cannot watch for programs leaving the bus: {error}");
            return;
        }
    };
    let server = connection.object_server();
    while let Some(signal) = changes.next().await {
        let Ok(args) = signal.args() else {
            continue;
        };
        let (BusName::Unique(name), None) = (args.name(), args.new_owner().as_ref()) else {
            continue;
        };
        for path in take(&requests, name.as_str()) {
            if let Ok(request) = server.interface::<_, Request>(&path).await {
                request.get().await.release(&connection).await;
            }
            if let Err(error) = server.remove::<Request, _>(&path).await {
                eprintln!("Could not release {path}: {error}");
            }
        }
        for path in take(&monitors, name.as_str()) {
            if let Err(error) = server.remove::<Monitor, _>(&path).await {
                eprintln!("Could not close {path}: {error}");
            }
            answered(&connection, &status, &path).await;
        }
    }
}

/// Forgets the paths of `owner`, and returns them
fn take(requests: &Requests, owner: &str) -> Vec<OwnedObjectPath> {
    let mut requests = lock(requests);
    let gone: Vec<OwnedObjectPath> = requests
        .iter()
        .filter(|(_, name)| name.as_str() == owner)
        .map(|(path, _)| path.clone())
        .collect();
    for path in &gone {
        requests.remove(path);
    }
    gone
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_once_when_every_monitor_has() {
        let path = |name| OwnedObjectPath::try_from(name).unwrap();
        let mut status = Status::default();
        assert!(!status.answered(Some(&path("/a"))), "nothing was asked");

        status.waiting = Some(HashSet::from([path("/a"), path("/b")]));
        assert!(!status.answered(None));
        assert!(!status.answered(Some(&path("/a"))));
        assert!(status.answered(Some(&path("/b"))));
        assert!(!status.answered(Some(&path("/b"))), "answered already");

        status.waiting = Some(HashSet::new());
        assert!(status.answered(None));
    }
}
