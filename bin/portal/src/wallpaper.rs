// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! `org.freedesktop.impl.portal.Wallpaper`: sets the picture of the desktop
//! background, which the lock screen draws too.
//!
//! A preview is a dialog, which the shell will show one day. Until then a
//! request for one fails: xdg-desktop-portal takes the preview as the user's
//! consent, so the picture is never applied unseen.

use settei::{engine::SettingsEngine, value::Value as Setting};
use zbus::{interface, zvariant::ObjectPath};

use crate::portal::{OTHER, Options, OptionsExt, SUCCESS};

const SCHEMA: &str = "io.liri.fluo.background";

pub(crate) struct Wallpaper {
    settings: Option<SettingsEngine>,
}

impl Wallpaper {
    pub(crate) fn load() -> Self {
        let settings = SettingsEngine::new(SCHEMA, None)
            .inspect_err(|error| eprintln!("Cannot set wallpapers: {error}"))
            .ok();
        Self { settings }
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
    #[zbus(name = "SetWallpaperURI")]
    async fn set_wallpaper_uri(
        &self,
        _handle: ObjectPath<'_>,
        app_id: &str,
        _parent_window: &str,
        uri: &str,
        options: Options,
    ) -> u32 {
        if options.boolean("show-preview").unwrap_or(false) {
            eprintln!("Not setting the wallpaper for {app_id}: previews need the shell");
            return OTHER;
        }
        // "background", "lockscreen" and "both" are all the same picture
        if !uri.contains(':') {
            eprintln!("Not setting the wallpaper for {app_id}: \"{uri}\" is no URI");
            return OTHER;
        }
        match self.set(uri) {
            Ok(()) => SUCCESS,
            Err(error) => {
                eprintln!("Could not set the wallpaper for {app_id}: {error}");
                OTHER
            }
        }
    }
}
