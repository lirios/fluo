// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! `org.freedesktop.impl.portal.Background`: which applications run, and
//! whether one may run in the background, which the user is asked in a dialog
//! of the shell's.
//!
//! `EnableAutostart` is left out: it is deprecated, and xdg-desktop-portal
//! writes autostart files itself.

use fluo_dialogs::{AccessRequest, BACKGROUND, Choice, GRANTED};
use tokio::sync::watch;
use zbus::{
    Connection, ObjectServer, interface, message::Header, object_server::SignalEmitter,
    zvariant::ObjectPath,
};

use crate::{
    frontend,
    portal::{Error, Options, PATH, SUCCESS, owned},
    shell::Shell,
    toplevels::AppStates,
};

// `result` of `NotifyBackground`: whether the application may run without a
// window
const FORBID: u32 = 0;
const ALLOW: u32 = 1;
const ALLOW_ONCE: u32 = 2;

/// The IDs of the question's one choice and of its answers
const CHOICE: &str = "background";
const ALLOWED: &str = "allow";
const FORBIDDEN: &str = "forbid";

pub(crate) struct Background {
    app_states: watch::Receiver<AppStates>,
    shell: Shell,
}

impl Background {
    pub(crate) fn new(app_states: watch::Receiver<AppStates>, shell: Shell) -> Self {
        Self { app_states, shell }
    }
}

/// What to ask about the application `app_id`, which calls itself `name`
fn question(app_id: &str, name: &str) -> AccessRequest {
    let option = |id: &str| (id.to_owned(), String::new());
    AccessRequest {
        app_id: app_id.to_owned(),
        kind: BACKGROUND.to_owned(),
        subject: name.to_owned(),
        choices: vec![Choice {
            id: CHOICE.to_owned(),
            label: String::new(),
            options: vec![option(ALLOWED), option(FORBIDDEN)],
            selected: ALLOWED.to_owned(),
        }],
        ..AccessRequest::default()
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

    /// Asks whether the application may go on. Only an answer of the user's
    /// forbids it, which gets the application killed: anything else allows
    /// this instance.
    #[allow(clippy::too_many_arguments)]
    #[zbus(out_args("response", "results"))]
    async fn notify_background(
        &self,
        #[zbus(connection)] connection: &Connection,
        #[zbus(header)] header: Header<'_>,
        #[zbus(object_server)] server: &ObjectServer,
        handle: ObjectPath<'_>,
        app_id: &str,
        name: &str,
    ) -> Result<(u32, Options), Error> {
        frontend::check(connection, &header).await?;
        let request = question(app_id, name);
        let id = self.shell.next_id();
        let asked = self.shell.dialogs().access_dialog(id, &request);
        let answer = self
            .shell
            .ask(connection, server, &header, &handle, id, asked)
            .await?;
        let result = match answer {
            Some((GRANTED, selected)) => match selected.first() {
                Some((_, value)) if value == ALLOWED => ALLOW,
                Some((_, value)) if value == FORBIDDEN => FORBID,
                _ => ALLOW_ONCE,
            },
            _ => ALLOW_ONCE,
        };
        let results = Options::from([("result".to_owned(), owned(result))]);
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
