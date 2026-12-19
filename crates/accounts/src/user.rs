// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! One account, asked once, for programs that need no more than that.

use zbus::{Connection, fdo::PropertiesProxy, names::InterfaceName, proxy::CacheProperties};

use crate::{
    UserProps,
    proxies::{AccountsProxy, SERVICE, USER_INTERFACE},
};

/// The account of the user `uid`, over `connection` to the system bus
pub async fn find_user(connection: &Connection, uid: u32) -> zbus::Result<UserProps> {
    let accounts = AccountsProxy::builder(connection)
        .cache_properties(CacheProperties::No)
        .build()
        .await?;
    let path = accounts.find_user_by_id(i64::from(uid)).await?;
    let properties = PropertiesProxy::builder(connection)
        .destination(SERVICE)?
        .path(path)?
        .cache_properties(CacheProperties::No)
        .build()
        .await?;
    let interface = InterfaceName::from_static_str_unchecked(USER_INTERFACE);
    let properties = properties
        .get_all(interface)
        .await
        .map_err(zbus::Error::from)?;
    Ok(UserProps::from_dbus(&properties))
}
