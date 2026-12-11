// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! A program's own login session, and what it asks of it.

use std::time::Duration;

use futures_util::{Stream, StreamExt};
use rustix::time::{ClockId, clock_gettime};
use zbus::Connection;

use crate::{Inhibitor, ManagerProxy, Mode, SessionProxy, What, find_session, inhibit};

/// The manager of logind on the system bus
pub async fn system_manager() -> zbus::Result<ManagerProxy<'static>> {
    ManagerProxy::new(&Connection::system().await?).await
}

/// The login session of this program, and logind's manager
pub struct Login {
    pub manager: ManagerProxy<'static>,
    pub session: SessionProxy<'static>,
    pub id: String,
    /// Not named by an id, so the children must be told which session it is
    pub found_by_pid: bool,
}

impl Login {
    /// Finds the login session by its id, such as `$XDG_SESSION_ID`, or else
    /// the one of this process
    pub async fn connect(session_id: Option<&str>) -> zbus::Result<Login> {
        Login::connect_on(&Connection::system().await?, session_id).await
    }

    /// Like [`Login::connect`], on a connection of the caller's
    pub async fn connect_on(
        connection: &Connection,
        session_id: Option<&str>,
    ) -> zbus::Result<Login> {
        let manager = ManagerProxy::new(connection).await?;
        let found = find_session(&manager, session_id).await?;
        let session = SessionProxy::builder(connection)
            .path(found.path)?
            .build()
            .await?;
        // logind has no more to say about a session that was asked for by its id
        let id = match session_id {
            Some(id) => id.to_owned(),
            None => session.id().await?,
        };
        Ok(Login {
            manager,
            session,
            id,
            found_by_pid: found.by_pid,
        })
    }

    /// A new session is not idle, whatever logind remembers
    pub async fn reset_idle_hint(&self) -> zbus::Result<()> {
        self.session.set_idle_hint(false).await
    }

    /// Holds back the shutdown of the system for a while, which is enough to
    /// log out
    pub async fn delay_shutdown(&self, who: &str, why: &str) -> zbus::Result<Inhibitor> {
        inhibit(&self.manager, What::SHUTDOWN, who, why, Mode::Delay).await
    }

    /// Yields each time the system is about to shut down or reboot
    pub async fn shutdowns(&self) -> zbus::Result<impl Stream<Item = ()> + Send + use<>> {
        let signals = self.manager.receive_prepare_for_shutdown().await?;
        Ok(signals.filter_map(|signal| async move {
            signal.args().is_ok_and(|args| args.start).then_some(())
        }))
    }
}

/// For how long the session has been idle, which is nothing while it is not
pub async fn idle_time(session: &SessionProxy<'_>) -> Duration {
    if !session.idle_hint().await.unwrap_or(false) {
        return Duration::ZERO;
    }
    let since = session.idle_since_hint_monotonic().await.unwrap_or(0);
    let now = clock_gettime(ClockId::Monotonic);
    let now = now.tv_sec as u64 * 1_000_000 + now.tv_nsec as u64 / 1000;
    Duration::from_micros(now.saturating_sub(since))
}
