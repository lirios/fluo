// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! The `org.freedesktop.impl.portal.Request` of an interaction with the user:
//! exported at the request's handle for as long as it lasts.

use std::{future::Future, sync::Arc};

use futures_util::{StreamExt, pin_mut};
use tokio::sync::Notify;
use zbus::{
    Connection, ObjectServer, fdo, interface,
    message::Header,
    names::{BusName, UniqueName},
    zvariant::ObjectPath,
};

use crate::{frontend, portal::Error};

/// Runs `interaction` while it is wanted. None when `Close` was called, or
/// `caller`, xdg-desktop-portal, left the bus: the interaction is dropped, and
/// what it showed is the caller's to take down.
pub(crate) async fn while_open<T>(
    connection: &Connection,
    server: &ObjectServer,
    handle: &ObjectPath<'_>,
    caller: UniqueName<'_>,
    interaction: impl Future<Output = T>,
) -> Result<Option<T>, Error> {
    let dbus = fdo::DBusProxy::new(connection).await?;
    let mut changes = dbus
        .receive_name_owner_changed_with_args(&[(0, caller.as_str())])
        .await?;

    let closed = Arc::new(Notify::new());
    let request = Request {
        closed: Arc::clone(&closed),
    };
    if !server.at(handle, request).await? {
        return Err(Error::Failed(format!("{handle} is in use")));
    }

    let gone = async {
        // It may have left before the changes were followed
        let name = BusName::Unique(caller.as_ref());
        if dbus.name_has_owner(name).await.unwrap_or(true) {
            // A unique name has one change left, to nobody
            changes.next().await;
        }
    };
    pin_mut!(gone, interaction);
    let answer = tokio::select! {
        biased;
        _ = closed.notified() => None,
        _ = gone => None,
        answer = interaction => Some(answer),
    };

    server.remove::<Request, _>(handle).await?;
    Ok(answer)
}

struct Request {
    closed: Arc<Notify>,
}

#[interface(name = "org.freedesktop.impl.portal.Request")]
impl Request {
    async fn close(
        &self,
        #[zbus(connection)] connection: &Connection,
        #[zbus(header)] header: Header<'_>,
    ) -> Result<(), Error> {
        frontend::check(connection, &header).await?;
        // Kept until it is waited for, if that has not happened yet
        self.closed.notify_one();
        Ok(())
    }
}
