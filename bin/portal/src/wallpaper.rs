// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! `org.freedesktop.impl.portal.Wallpaper`: sets the picture of the desktop
//! background, which the lock screen draws too.
//!
//! A preview is a dialog of the shell's. xdg-desktop-portal takes it as the
//! user's consent, so the picture is never applied unless the user saw it and
//! agreed.

use fluo_dialogs::{AccessRequest, ENDED, GRANTED, WALLPAPER};
use settei::{engine::SettingsEngine, value::Value as Setting};
use zbus::{Connection, ObjectServer, interface, message::Header, zvariant::ObjectPath};

use crate::{
    frontend,
    portal::{Error, OTHER, Options, OptionsExt, SUCCESS},
    shell::Shell,
};

const SCHEMA: &str = "io.liri.fluo.background";

pub(crate) struct Wallpaper {
    settings: Option<SettingsEngine>,
    shell: Shell,
}

impl Wallpaper {
    pub(crate) fn load(shell: Shell) -> Self {
        let settings = SettingsEngine::new(SCHEMA, None)
            .inspect_err(|error| eprintln!("Cannot set wallpapers: {error}"))
            .ok();
        Self { settings, shell }
    }

    fn set(&self, uri: &str) -> Result<(), String> {
        let settings = self
            .settings
            .as_ref()
            .ok_or_else(|| format!("there is no {SCHEMA} schema"))?;
        settings
            .set("picture-url", &Setting::String(uri.to_owned()))
            .and_then(|()| settings.set("mode", &Setting::String("wallpaper".into())))
            .map_err(|error| error.to_string())
    }
}

#[interface(name = "org.freedesktop.impl.portal.Wallpaper")]
impl Wallpaper {
    #[allow(clippy::too_many_arguments)]
    #[zbus(name = "SetWallpaperURI")]
    async fn set_wallpaper_uri(
        &self,
        #[zbus(connection)] connection: &Connection,
        #[zbus(header)] header: Header<'_>,
        #[zbus(object_server)] server: &ObjectServer,
        handle: ObjectPath<'_>,
        app_id: &str,
        _parent_window: &str,
        uri: &str,
        options: Options,
    ) -> Result<u32, Error> {
        frontend::check(connection, &header).await?;
        // "background", "lockscreen" and "both" are all the same picture
        if !uri.contains(':') {
            eprintln!("Not setting the wallpaper for {app_id}: \"{uri}\" is no URI");
            return Ok(OTHER);
        }
        if options.boolean("show-preview").unwrap_or(false) {
            // The shell loads the picture, and nothing from the network
            if !uri.starts_with("file:") {
                eprintln!("Not setting the wallpaper for {app_id}: \"{uri}\" is no file");
                return Ok(OTHER);
            }
            let request = AccessRequest {
                app_id: app_id.to_owned(),
                kind: WALLPAPER.to_owned(),
                image: uri.to_owned(),
                ..AccessRequest::default()
            };
            let id = self.shell.next_id();
            let asked = self.shell.dialogs().access_dialog(id, &request);
            let answer = self
                .shell
                .ask(connection, server, &header, &handle, id, asked)
                .await?;
            match answer {
                Some((GRANTED, _)) => {}
                Some((response, _)) => return Ok(response.min(ENDED)),
                None => return Ok(OTHER),
            }
        }
        let response = match self.set(uri) {
            Ok(()) => SUCCESS,
            Err(error) => {
                eprintln!("Could not set the wallpaper for {app_id}: {error}");
                OTHER
            }
        };
        Ok(response)
    }
}
