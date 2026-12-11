// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! Fluo's login session as smithay's session: libinput and the DRM device are
//! opened through it, so that logind can take them away.

use std::{error::Error, fmt, os::fd::OwnedFd, path::Path};

use fluo_logind::controller::{self, Controller, Event};
use rustix::fs::OFlags;
use smithay::{
    backend::session::{AsErrno, Session},
    reexports::calloop::channel::{self, Channel},
};
use zbus::blocking::Connection;

/// An error from logind, with the errno smithay passes on to libinput
#[derive(Debug)]
pub(crate) struct SessionError(controller::Error);

impl fmt::Display for SessionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

impl Error for SessionError {}

impl SessionError {
    /// Whether another program holds the device.
    pub(super) fn is_busy(&self) -> bool {
        self.0.is_busy()
    }
}

impl AsErrno for SessionError {
    fn as_errno(&self) -> Option<i32> {
        Some(self.0.raw_os_error())
    }
}

impl From<controller::Error> for SessionError {
    fn from(error: controller::Error) -> Self {
        SessionError(error)
    }
}

/// Fluo's login session, with Fluo as its controller. Clones share it.
#[derive(Clone)]
pub(crate) struct LogindSession(Controller);

impl LogindSession {
    /// Takes control of the login session named by `XDG_SESSION_ID`, or else
    /// of the one this process belongs to, and follows what logind tells it.
    pub(super) fn new() -> Result<(LogindSession, Channel<Event>), Box<dyn Error>> {
        let connection = Connection::system()?;
        let id = std::env::var("XDG_SESSION_ID")
            .ok()
            .filter(|id| !id.is_empty());
        let controller =
            Controller::take(&connection, id.as_deref()).map_err(|error| match error {
                controller::Error::NoSeat(_) => format!(
                    "{error}: start Fluo from a console login or a display manager, \
                     or use --backend=winit inside another desktop"
                ),
                _ => format!("could not take control of the login session: {error}"),
            })?;
        // A session started from a console login is a tty session until now
        if let Err(error) = controller.set_type("wayland") {
            eprintln!("Could not mark the login session as a Wayland session: {error}");
        }
        let (sender, events) = channel::channel();
        // The event loop is gone once nothing receives: so is the compositor
        controller.watch(move |event| sender.send(event).is_ok())?;
        Ok((LogindSession(controller), events))
    }

    pub(super) fn controller(&self) -> &Controller {
        &self.0
    }
}

impl Session for LogindSession {
    type Error = SessionError;

    // logind opens devices itself, read-write, close-on-exec and non-blocking
    fn open(&mut self, path: &Path, _flags: OFlags) -> Result<OwnedFd, SessionError> {
        Ok(self.0.open(path)?)
    }

    fn close(&mut self, fd: OwnedFd) -> Result<(), SessionError> {
        Ok(self.0.close(fd)?)
    }

    fn change_vt(&mut self, vt: i32) -> Result<(), SessionError> {
        let vt = u32::try_from(vt).map_err(|_| {
            SessionError(controller::Error::Io(
                std::io::ErrorKind::InvalidInput.into(),
            ))
        })?;
        Ok(self.0.switch_to(vt)?)
    }

    fn is_active(&self) -> bool {
        self.0.is_active()
    }

    fn seat(&self) -> String {
        self.0.seat().to_owned()
    }
}
