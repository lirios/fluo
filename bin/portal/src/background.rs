// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! `org.freedesktop.impl.portal.Background`: which applications run, and
//! applications running in the background.
//!
//! `EnableAutostart` is left out: it is deprecated, and xdg-desktop-portal
//! writes autostart files itself.

use tokio::sync::watch;
use zbus::{
    Connection, interface, message::Header, object_server::SignalEmitter, zvariant::ObjectPath,
};

use crate::{
    frontend,
    portal::{Error, Options, PATH, SUCCESS, owned},
    toplevels::AppStates,
};

/// `result` of `NotifyBackground`: allow this instance only
const ALLOW_ONCE: u32 = 2;

pub(crate) struct Background {
    app_states: watch::Receiver<AppStates>,
}

impl Background {
    pub(crate) fn new(app_states: watch::Receiver<AppStates>) -> Self {
        Self { app_states }
    }
}

#[interface(name = "org.freedesktop.impl.portal.Background")]
impl Background {
    /// Applications with no window are not listed: they run in the background
    async fn get_app_state(
        &self,
        #[zbus(connection)] connection: &Connection,
        #[zbus(header)] header: Header<'_>,
    ) -> Result<Options, Error> {
        frontend::check(connection, &header).await?;
        let states = self
            .app_states
            .borrow()
            .iter()
            .map(|(app_id, state)| (app_id.clone(), owned(*state)))
            .collect();
        Ok(states)
    }

    /// Lets the application go on. Asking the user needs a dialog that the
    /// shell does not have yet.
    #[zbus(out_args("response", "results"))]
    async fn notify_background(
        &self,
        #[zbus(connection)] connection: &Connection,
        #[zbus(header)] header: Header<'_>,
        _handle: ObjectPath<'_>,
        _app_id: &str,
        _name: &str,
    ) -> Result<(u32, Options), Error> {
        frontend::check(connection, &header).await?;
        let results = Options::from([("result".to_owned(), owned(ALLOW_ONCE))]);
        Ok((SUCCESS, results))
    }

    #[zbus(signal)]
    async fn running_applications_changed(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;
}

/// Tells xdg-desktop-portal when the running applications change
pub(crate) async fn follow(connection: Connection, mut app_states: watch::Receiver<AppStates>) {
    let emitter = match SignalEmitter::new(&connection, PATH) {
        Ok(emitter) => emitter,
        Err(error) => {
            eprintln!("Cannot report running applications: {error}");
            return;
        }
    };
    while app_states.changed().await.is_ok() {
        if let Err(error) = Background::running_applications_changed(&emitter).await {
            eprintln!("Could not emit RunningApplicationsChanged: {error}");
        }
    }
}
