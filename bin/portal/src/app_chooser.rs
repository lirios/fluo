// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! `org.freedesktop.impl.portal.AppChooser`: asks the user which application
//! to open something with, in a dialog of the shell's.
//!
//! The `modal`, `content_type` and `activation_token` options and the parent
//! window are left out, and no activation token is returned: Fluo's compositor
//! has no activation protocol yet.

use std::{
    collections::{HashMap, hash_map::Entry},
    sync::{Mutex, MutexGuard},
};

use fluo_dialogs::{AppChooserRequest, ENDED, GRANTED};
use zbus::{
    Connection, ObjectServer, interface,
    message::Header,
    zvariant::{ObjectPath, OwnedObjectPath},
};

use crate::{
    frontend,
    portal::{Error, OTHER, Options, OptionsExt, owned},
    shell::Shell,
};

pub(crate) struct AppChooser {
    shell: Shell,
    /// The ID the shell knows each open request by
    requests: Mutex<HashMap<OwnedObjectPath, u32>>,
}

impl AppChooser {
    pub(crate) fn new(shell: Shell) -> Self {
        Self {
            shell,
            requests: Mutex::default(),
        }
    }

    fn requests(&self) -> MutexGuard<'_, HashMap<OwnedObjectPath, u32>> {
        self.requests
            .lock()
            .unwrap_or_else(|error| error.into_inner())
    }
}

#[interface(name = "org.freedesktop.impl.portal.AppChooser")]
impl AppChooser {
    #[allow(clippy::too_many_arguments)]
    #[zbus(out_args("response", "results"))]
    async fn choose_application(
        &self,
        #[zbus(connection)] connection: &Connection,
        #[zbus(header)] header: Header<'_>,
        #[zbus(object_server)] server: &ObjectServer,
        handle: ObjectPath<'_>,
        app_id: String,
        _parent_window: &str,
        choices: Vec<String>,
        options: Options,
    ) -> Result<(u32, Options), Error> {
        frontend::check(connection, &header).await?;
        let text = |key| options.string(key).unwrap_or_default().to_owned();
        let request = AppChooserRequest {
            app_id,
            choices,
            last_choice: text("last_choice"),
            uri: text("uri"),
            filename: text("filename"),
        };

        let id = self.shell.next_id();
        let path = OwnedObjectPath::from(handle.to_owned());
        match self.requests().entry(path.clone()) {
            Entry::Occupied(_) => return Err(Error::Failed(format!("{path} is in use"))),
            Entry::Vacant(entry) => entry.insert(id),
        };
        let asked = self.shell.dialogs().choose_application(id, &request);
        let answer = self
            .shell
            .ask(connection, server, &header, &handle, id, asked)
            .await;
        self.requests().remove(&path);

        let Some((response, choice)) = answer? else {
            return Ok((OTHER, Options::new()));
        };
        let mut results = Options::new();
        if response == GRANTED {
            results.insert("choice".to_owned(), owned(choice));
        }
        Ok((response.min(ENDED), results))
    }

    async fn update_choices(
        &self,
        #[zbus(connection)] connection: &Connection,
        #[zbus(header)] header: Header<'_>,
        handle: ObjectPath<'_>,
        choices: Vec<String>,
    ) -> Result<(), Error> {
        frontend::check(connection, &header).await?;
        let path = OwnedObjectPath::from(handle.to_owned());
        let id = self.requests().get(&path).copied();
        let id = id.ok_or_else(|| Error::NotFound(format!("there is no request at {path}")))?;
        if let Err(error) = self.shell.dialogs().update_choices(id, &choices).await {
            eprintln!("The shell did not take the new choices: {error}");
        }
        Ok(())
    }
}
