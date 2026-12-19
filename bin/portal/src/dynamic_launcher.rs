// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! `org.freedesktop.impl.portal.DynamicLauncher`, version 1: asks the user to
//! confirm a launcher that an application installs, in a dialog of the
//! shell's. xdg-desktop-portal writes its desktop entry and icon.
//!
//! The `modal` and `editable_icon` options and the parent window are left out:
//! the icon is the application's.

use std::{fs, path::PathBuf, sync::Arc};

use fluo_dialogs::{ENDED, GRANTED, LauncherRequest};
use zbus::{
    Connection, ObjectServer, interface,
    message::Header,
    zvariant::{ObjectPath, OwnedValue, Value},
};

use crate::{
    files::Files,
    frontend,
    notification::serialized,
    portal::{Error, OTHER, Options, OptionsExt, owned},
    shell::Shell,
};

// Bits of `SupportedLauncherTypes`
const APPLICATION: u32 = 1;
const WEBAPP: u32 = 2;

pub(crate) struct DynamicLauncher {
    shell: Shell,
    files: Arc<Files>,
}

impl DynamicLauncher {
    pub(crate) fn new(shell: Shell, files: Arc<Files>) -> Self {
        Self { shell, files }
    }

    /// The icon, written where the shell can read it
    fn store(&self, icon: &Value<'static>) -> Option<PathBuf> {
        let Some(("bytes", Value::Array(array))) = serialized(icon) else {
            return None;
        };
        let bytes: Vec<u8> = array
            .iter()
            .filter_map(|byte| match byte {
                Value::U8(byte) => Some(*byte),
                _ => None,
            })
            .collect();
        self.files
            .write(&bytes)
            .inspect_err(|error| eprintln!("Cannot show the icon of a launcher: {error}"))
            .ok()
    }
}

#[interface(name = "org.freedesktop.impl.portal.DynamicLauncher")]
impl DynamicLauncher {
    #[allow(clippy::too_many_arguments)]
    #[zbus(out_args("response", "results"))]
    async fn prepare_install(
        &self,
        #[zbus(connection)] connection: &Connection,
        #[zbus(header)] header: Header<'_>,
        #[zbus(object_server)] server: &ObjectServer,
        handle: ObjectPath<'_>,
        app_id: String,
        _parent_window: &str,
        name: String,
        icon_v: OwnedValue,
        options: Options,
    ) -> Result<(u32, Options), Error> {
        frontend::check(connection, &header).await?;
        let icon = self.store(&icon_v);
        let webapp = matches!(
            options.value("launcher_type"),
            Some(Value::U32(kind)) if *kind == WEBAPP
        );
        let target = options.string("target").filter(|_| webapp);
        let request = LauncherRequest {
            app_id,
            name,
            // The path has nothing to escape: the runtime directory and a number
            icon: icon
                .as_ref()
                .map(|path| format!("file://{}", path.display()))
                .unwrap_or_default(),
            address: target.unwrap_or_default().to_owned(),
            editable_name: options.boolean("editable_name").unwrap_or(true),
        };

        let id = self.shell.next_id();
        let asked = self.shell.dialogs().install_launcher(id, &request);
        let answer = self
            .shell
            .ask(connection, server, &header, &handle, id, asked)
            .await;
        if let Some(path) = icon {
            let _ = fs::remove_file(path);
        }

        let Some((response, name)) = answer? else {
            return Ok((OTHER, Options::new()));
        };
        let mut results = Options::new();
        if response == GRANTED {
            results.insert("name".to_owned(), owned(name));
            // The icon is a variant itself, as it came
            let icon = icon_v
                .try_clone()
                .and_then(|icon| OwnedValue::try_from(Value::Value(Box::new(icon.into()))))
                .map_err(|error| Error::Failed(error.to_string()))?;
            results.insert("icon".to_owned(), icon);
        }
        Ok((response.min(ENDED), results))
    }

    /// No application may install launchers without asking the user
    async fn request_install_token(
        &self,
        #[zbus(connection)] connection: &Connection,
        #[zbus(header)] header: Header<'_>,
        _app_id: &str,
        _options: Options,
    ) -> Result<u32, Error> {
        frontend::check(connection, &header).await?;
        Ok(OTHER)
    }

    #[zbus(property, name = "SupportedLauncherTypes")]
    fn supported_launcher_types(&self) -> u32 {
        APPLICATION | WEBAPP
    }

    #[zbus(property, name = "version")]
    fn version(&self) -> u32 {
        1
    }
}
