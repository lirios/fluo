// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! The session's place in logind: its login session, and the delay that lets
//! it log out before the system shuts down.
//!
//! Locking is the shell's business: it follows the session's Lock and Unlock
//! signals, sets LockedHint and delays sleep itself.
//!
//! TODO: the power, suspend and hibernate keys and the lid switch stay with
//! logind until the compositor handles them. The compositor, not the session,
//! will block them in logind then, because it reads the input devices.

use fluo_logind::{Inhibitor, Login};
use futures_util::StreamExt;
use tokio::sync::mpsc;

use crate::session::Event;

pub(crate) struct Logind {
    pub(crate) login: Login,
    shutdown_delay: Option<Inhibitor>,
}

impl Logind {
    /// Finds the login session, from XDG_SESSION_ID or else from this process
    pub(crate) async fn connect(session_id: Option<&str>) -> zbus::Result<Self> {
        Ok(Self {
            login: Login::connect(session_id).await?,
            shutdown_delay: None,
        })
    }

    pub(crate) async fn start(&mut self) {
        if let Err(error) = self.login.reset_idle_hint().await {
            eprintln!("Could not reset the idle hint: {error}");
        }
        match self
            .login
            .delay_shutdown(
                "Fluo/Shutdown",
                "Fluo logs out before the system shuts down",
            )
            .await
        {
            Ok(fd) => self.shutdown_delay = Some(fd),
            Err(error) => eprintln!("Could not delay shutdown: {error}"),
        }
    }

    /// Asks the session to log out when the system is about to shut down
    pub(crate) async fn watch_shutdown(&self, events: mpsc::UnboundedSender<Event>) {
        let mut shutdowns = match self.login.shutdowns().await {
            Ok(shutdowns) => Box::pin(shutdowns),
            Err(error) => {
                eprintln!("Could not watch for shutdown: {error}");
                return;
            }
        };
        let task = async move {
            while shutdowns.next().await.is_some() {
                let _ = events.send(Event::SystemShutdown);
            }
        };
        tokio::spawn(task);
    }

    /// Lets shutdown go on, once the session is down
    pub(crate) fn release(&mut self) {
        self.shutdown_delay = None;
    }
}
