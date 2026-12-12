// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! `org.freedesktop.impl.portal.Inhibit`: keeps the system awake for an
//! application, with logind inhibitor locks.
//!
//! Each call exports an `org.freedesktop.impl.portal.Request` at its handle,
//! and the lock lasts until `Close` is called on it, or until the caller,
//! xdg-desktop-portal, leaves the bus.
//!
//! Fluo cannot hold back logging out or switching users yet, so those flags
//! are ignored. Monitoring the session state (`CreateMonitor`) needs a
//! query-end phase that fluo-session does not have.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, MutexGuard},
};

use fluo_logind::{Inhibitor, ManagerProxy, Mode, What, inhibit, system_manager};
use futures_util::StreamExt;
use tokio::sync::OnceCell;
use zbus::{
    Connection, ObjectServer, fdo, interface,
    message::Header,
    names::{BusName, OwnedUniqueName},
    zvariant::{ObjectPath, OwnedObjectPath},
};

use crate::{
    frontend,
    portal::{Error, Options, OptionsExt},
};

// Flags of Inhibit(); logging out (1) and switching users (2) have no lock
const SUSPEND: u32 = 4;
const IDLE: u32 = 8;

/// The open requests and who asked for them, shared by every request
pub(crate) type Requests = Arc<Mutex<HashMap<OwnedObjectPath, OwnedUniqueName>>>;

fn lock(requests: &Requests) -> MutexGuard<'_, HashMap<OwnedObjectPath, OwnedUniqueName>> {
    requests.lock().unwrap_or_else(|error| error.into_inner())
}

#[derive(Default)]
pub(crate) struct Inhibit {
    logind: OnceCell<ManagerProxy<'static>>,
    requests: Requests,
}

impl Inhibit {
    /// The open requests, for [`release_when_gone`]
    pub(crate) fn requests(&self) -> Requests {
        self.requests.clone()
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

/// Releases the inhibitors of callers that leave the bus without closing
pub(crate) async fn release_when_gone(connection: Connection, requests: Requests) {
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
    while let Some(signal) = changes.next().await {
        let Ok(args) = signal.args() else {
            continue;
        };
        let (BusName::Unique(name), None) = (args.name(), args.new_owner().as_ref()) else {
            continue;
        };
        let gone: Vec<OwnedObjectPath> = {
            let mut requests = lock(&requests);
            let gone = requests
                .iter()
                .filter(|(_, owner)| owner.as_str() == name.as_str())
                .map(|(path, _)| path.clone())
                .collect::<Vec<_>>();
            for path in &gone {
                requests.remove(path);
            }
            gone
        };
        for path in gone {
            if let Err(error) = connection.object_server().remove::<Request, _>(&path).await {
                eprintln!("Could not release {path}: {error}");
            }
        }
    }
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
