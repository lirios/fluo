// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! `org.freedesktop.impl.portal.Access`: asks the user to allow or deny
//! something, in a dialog of the shell's.
//!
//! The `modal` option and the parent window are left out: the shell's dialogs
//! are always modal, and belong to no window.

use fluo_dialogs::{AccessRequest, Choice, ENDED, GRANTED};
use zbus::{
    Connection, ObjectServer, interface,
    message::Header,
    zvariant::{ObjectPath, OwnedValue},
};

use crate::{
    frontend,
    portal::{Error, OTHER, Options, OptionsExt, owned},
    shell::Shell,
};

pub(crate) struct Access {
    shell: Shell,
}

impl Access {
    pub(crate) fn new(shell: Shell) -> Self {
        Self { shell }
    }
}

#[interface(name = "org.freedesktop.impl.portal.Access")]
impl Access {
    #[allow(clippy::too_many_arguments)]
    #[zbus(out_args("response", "results"))]
    async fn access_dialog(
        &self,
        #[zbus(connection)] connection: &Connection,
        #[zbus(header)] header: Header<'_>,
        #[zbus(object_server)] server: &ObjectServer,
        handle: ObjectPath<'_>,
        app_id: String,
        _parent_window: &str,
        title: String,
        subtitle: String,
        body: String,
        mut options: Options,
    ) -> Result<(u32, Options), Error> {
        frontend::check(connection, &header).await?;
        let text = |key| options.string(key).unwrap_or_default().to_owned();
        let mut request = AccessRequest {
            app_id,
            title,
            subtitle,
            body,
            deny_label: text("deny_label"),
            grant_label: text("grant_label"),
            icon: text("icon"),
            ..AccessRequest::default()
        };
        request.choices = choices(options.remove("choices"));

        let id = self.shell.next_id();
        let asked = self.shell.dialogs().access_dialog(id, &request);
        let answer = self
            .shell
            .ask(connection, server, &header, &handle, id, asked)
            .await?;
        let Some((response, selected)) = answer else {
            return Ok((OTHER, Options::new()));
        };
        let mut results = Options::new();
        if response == GRANTED && !selected.is_empty() {
            results.insert("choices".to_owned(), owned(selected));
        }
        Ok((response.min(ENDED), results))
    }
}

/// The `choices` option, `a(ssa(ss)s)`; anything else counts as none
fn choices(value: Option<OwnedValue>) -> Vec<Choice> {
    let Some(value) = value else {
        return Vec::new();
    };
    Vec::<Choice>::try_from(value).unwrap_or_else(|error| {
        eprintln!("Ignoring choices that are not choices: {error}");
        Vec::new()
    })
}
