// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! `org.freedesktop.impl.portal.Inhibit`: keeps the system awake for an
//! application, with logind inhibitor locks, and tells it when the screen is
//! locked.
//!
//! Each call exports an `org.freedesktop.impl.portal.Request` at its handle,
//! and the lock lasts until `Close` is called on it, or until the caller,
//! xdg-desktop-portal, leaves the bus.
//!
//! Fluo cannot hold back logging out or switching users yet, so those flags
//! are ignored. A monitor (`CreateMonitor`) never hears that the session is
//! about to end, as fluo-session has no query-end phase: `QueryEndResponse`
//! has nothing to answer.

use std::{
    collections::HashMap,
    env,
    sync::{Arc, Mutex, MutexGuard},
};

use fluo_logind::{
    AUTO_SESSION, Inhibitor, Login, ManagerProxy, Mode, SessionProxy, What, inhibit, system_manager,
};
use futures_util::StreamExt;
use tokio::sync::OnceCell;
use zbus::{
    Connection, ObjectServer, fdo, interface,
    message::Header,
    names::{BusName, OwnedUniqueName},
    object_server::{ResponseDispatchNotifier, SignalEmitter},
    proxy::CacheProperties,
    zvariant::{ObjectPath, OwnedObjectPath, Value},
};

use crate::{
    frontend,
    portal::{Error, Options, OptionsExt, PATH, SUCCESS},
};

// Flags of Inhibit(); logging out (1) and switching users (2) have no lock
const SUSPEND: u32 = 4;
const IDLE: u32 = 8;

/// `session-state` of `StateChanged`: the session goes on
const RUNNING: u32 = 1;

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
    /// The login session, followed once there is a monitor. None when logind
    /// does not say which it is.
    session: OnceCell<Option<SessionProxy<'static>>>,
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
            // Methods run on zbus's executor, not on Tokio's
            let follow = follow_lock(connection.clone(), session.clone(), self.monitors.clone());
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
        let what = what(flags);
        let inhibitor = if what.is_empty() {
            None
        } else {
            let who = if app_id.is_empty() {
                "Unknown application"
            } else {
                app_id
            };
            let why = options
                .string("reason")
                .filter(|reason| !reason.is_empty())
                .unwrap_or("Asked by the application");
            let manager = self.logind().await?;
            Some(inhibit(manager, what, who, why, Mode::Block).await?)
        };
        let path = OwnedObjectPath::from(handle.to_owned());
        let request = Request {
            inhibitor: Mutex::new(inhibitor),
            requests: self.requests.clone(),
        };
        if !server.at(&path, request).await? {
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
        let locked = match self.session(connection).await {
            Some(session) => session.locked_hint().await.unwrap_or(false),
            None => false,
        };
        let path = OwnedObjectPath::from(session_handle.to_owned());
        let monitor = Monitor {
            monitors: self.monitors.clone(),
        };
        if !server.at(&path, monitor).await? {
            return Err(Error::Failed(format!("{path} is in use")));
        }
        lock(&self.monitors).insert(path.clone(), owner);

        // xdg-desktop-portal knows the session once it has the reply, so the
        // first state goes after it
        let (reply, sent) = ResponseDispatchNotifier::new(SUCCESS);
        let announced = connection.clone();
        let first = async move {
            sent.await;
            announce(&announced, &path, locked).await;
        };
        connection
            .executor()
            .spawn(first, "announce the state")
            .detach();
        Ok(reply)
    }

    /// Nothing to do: no monitor is asked whether the session may end
    async fn query_end_response(
        &self,
        #[zbus(connection)] connection: &Connection,
        #[zbus(header)] header: Header<'_>,
        _session_handle: ObjectPath<'_>,
    ) -> Result<(), Error> {
        frontend::check(connection, &header).await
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
async fn announce(connection: &Connection, path: &ObjectPath<'_>, locked: bool) {
    let state = HashMap::from([
        ("screensaver-active", Value::from(locked)),
        ("session-state", Value::from(RUNNING)),
    ]);
    let emitted = async {
        let emitter = SignalEmitter::new(connection, PATH)?;
        Inhibit::state_changed(&emitter, path, state).await
    };
    if let Err(error) = emitted.await {
        eprintln!("Could not emit StateChanged: {error}");
    }
}

/// Tells every monitor when the screen is locked or unlocked
async fn follow_lock(connection: Connection, session: SessionProxy<'static>, monitors: Requests) {
    let mut changes = session.receive_locked_hint_changed().await;
    let mut was = None;
    while let Some(change) = changes.next().await {
        let Ok(locked) = change.get().await else {
            continue;
        };
        // The first one is the value there is, which the monitors were told
        let first = was.is_none();
        if was.replace(locked) == Some(locked) || first {
            continue;
        }
        let paths: Vec<OwnedObjectPath> = lock(&monitors).keys().cloned().collect();
        for path in paths {
            announce(&connection, &path, locked).await;
        }
    }
}

/// One monitor, until it is closed
struct Monitor {
    monitors: Requests,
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

/// What logind holds back for `flags`
fn what(flags: u32) -> What {
    let mut what = What::empty();
    if flags & SUSPEND != 0 {
        what |= What::SLEEP;
    }
    if flags & IDLE != 0 {
        what |= What::IDLE;
    }
    what
}

/// One inhibition, until it is closed
struct Request {
    inhibitor: Mutex<Option<Inhibitor>>,
    requests: Requests,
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
        self.inhibitor
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .take();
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
            if let Err(error) = server.remove::<Request, _>(&path).await {
                eprintln!("Could not release {path}: {error}");
            }
        }
        for path in take(&monitors, name.as_str()) {
            if let Err(error) = server.remove::<Monitor, _>(&path).await {
                eprintln!("Could not close {path}: {error}");
            }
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

    const LOGOUT: u32 = 1;
    const USER_SWITCH: u32 = 2;

    #[test]
    fn maps_flags_to_logind_locks() {
        assert_eq!(what(SUSPEND), What::SLEEP);
        assert_eq!(what(IDLE), What::IDLE);
        assert_eq!(what(SUSPEND | IDLE | LOGOUT), What::SLEEP | What::IDLE);
        assert!(what(LOGOUT | USER_SWITCH).is_empty());
    }
}
