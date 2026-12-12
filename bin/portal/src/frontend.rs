// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! Who may call the backend: xdg-desktop-portal, and nobody else. Every method
//! of every interface checks it, `Request.Close` included.
//!
//! What counts is the program the caller runs, not the bus name it owns, which
//! any program can claim.

use std::{env, path::PathBuf};

use zbus::{Connection, fdo::DBusProxy, message::Header, names::BusName};

use crate::portal::Error;

/// Where distributions install xdg-desktop-portal
const INSTALLED: [&str; 3] = [
    "/usr/libexec/xdg-desktop-portal",
    "/usr/lib/xdg-desktop-portal",
    "/usr/local/libexec/xdg-desktop-portal",
];

/// Names it where it is installed elsewhere, in the environment of the backend
/// or of the build
const VARIABLE: &str = "FLUO_XDG_DESKTOP_PORTAL_PATH";

fn programs() -> Vec<PathBuf> {
    let named = env::var_os(VARIABLE)
        .filter(|path| !path.is_empty())
        .map(PathBuf::from)
        .or_else(|| option_env!("FLUO_XDG_DESKTOP_PORTAL_PATH").map(PathBuf::from));
    match named {
        Some(path) => vec![path],
        None => INSTALLED.map(PathBuf::from).to_vec(),
    }
}

/// Refuses a call that does not come from xdg-desktop-portal
pub(crate) async fn check(connection: &Connection, header: &Header<'_>) -> Result<(), Error> {
    let denied = || Error::NotAllowed("Only xdg-desktop-portal may call the backend".into());
    let sender = header.sender().ok_or_else(denied)?;
    let pid = DBusProxy::new(connection)
        .await?
        .get_connection_unix_process_id(BusName::Unique(sender.as_ref()))
        .await
        .map_err(|_| denied())?;
    if programs()
        .iter()
        .any(|program| fluo_dialogs::runs(pid, program))
    {
        return Ok(());
    }
    eprintln!(
        "Refused a call from process {pid}, which is not xdg-desktop-portal; \
         {VARIABLE} names it where it is installed elsewhere"
    );
    Err(denied())
}
