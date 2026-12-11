// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! Writing backlight brightness through logind, so no special permissions or
//! udev rules are needed.

use zbus::zvariant::OwnedObjectPath;

use crate::{AUTO_SESSION, SessionProxyBlocking};

/// Writes brightness through a login session. It is blocking, and does not wait
/// for logind to answer.
pub struct Writer {
    session: SessionProxyBlocking<'static>,
}

impl Writer {
    /// Writes for a login session, or for [`AUTO_SESSION`] when none is given
    pub fn new(
        connection: &zbus::blocking::Connection,
        session: Option<OwnedObjectPath>,
    ) -> zbus::Result<Writer> {
        let path = match session {
            Some(path) => path,
            None => OwnedObjectPath::try_from(AUTO_SESSION)?,
        };
        let session = SessionProxyBlocking::builder(connection)
            .path(path)?
            .build()?;
        Ok(Writer { session })
    }

    /// Writes for the session of the caller, through the system bus
    pub fn system() -> zbus::Result<Writer> {
        Writer::new(&zbus::blocking::Connection::system()?, None)
    }

    /// Sets the raw brightness of a backlight device, named as in
    /// `/sys/class/backlight`
    pub fn set_backlight(&self, name: &str, raw: u32) -> zbus::Result<()> {
        self.session.set_brightness("backlight", name, raw)
    }
}
