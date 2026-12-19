// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! `org.freedesktop.impl.portal.Lockdown`: what the administrator or the user
//! takes away from sandboxed applications, kept in the settings of
//! `io.liri.fluo.lockdown`. xdg-desktop-portal does the refusing.

use std::sync::{Arc, Mutex};

use settei::{backends::Watch, engine::SettingsEngine, value::Value as Setting};
use tokio::sync::mpsc;
use zbus::{Connection, fdo, interface, message::Header};

use crate::{frontend, portal::PATH};

const SCHEMA: &str = "io.liri.fluo.lockdown";

pub(crate) struct Lockdown {
    settings: Option<SettingsEngine>,
    // A watch is Send but not Sync
    _watch: Mutex<Option<Watch>>,
}

impl Lockdown {
    /// The settings, and where the keys that change are reported
    pub(crate) fn load() -> (Self, mpsc::UnboundedReceiver<String>) {
        let (sender, changes) = mpsc::unbounded_channel();
        let settings = SettingsEngine::new(SCHEMA, None)
            .inspect_err(|error| eprintln!("Cannot lock anything down: {error}"))
            .ok();
        let watch = settings.as_ref().and_then(|settings| {
            let callback = Arc::new(move |key: &str| {
                let _ = sender.send(key.to_owned());
            });
            settings
                .watch(callback)
                .inspect_err(|error| eprintln!("Cannot follow changes to {SCHEMA}: {error}"))
                .ok()
        });
        let lockdown = Self {
            settings,
            _watch: Mutex::new(watch),
        };
        (lockdown, changes)
    }

    /// Whether `key` is set. Without the schema nothing is locked down.
    fn get(&self, key: &str) -> bool {
        let value = self.settings.as_ref().map(|settings| settings.get(key));
        matches!(value, Some(Ok(Setting::Bool(true))))
    }

    /// Sets `key` for xdg-desktop-portal, the only one that may
    async fn set(
        &self,
        connection: &Connection,
        header: Option<Header<'_>>,
        key: &str,
        value: bool,
    ) -> fdo::Result<()> {
        let denied = |error: String| fdo::Error::AccessDenied(error);
        let header = header.ok_or_else(|| denied("the caller has no name".into()))?;
        frontend::check(connection, &header)
            .await
            .map_err(|error| denied(error.to_string()))?;
        let settings = self
            .settings
            .as_ref()
            .ok_or_else(|| fdo::Error::Failed(format!("there is no {SCHEMA} schema")))?;
        settings
            .set(key, &Setting::Bool(value))
            .map_err(|error| fdo::Error::Failed(error.to_string()))
    }
}

#[interface(name = "org.freedesktop.impl.portal.Lockdown")]
impl Lockdown {
    #[zbus(property, name = "disable-printing")]
    fn disable_printing(&self) -> bool {
        self.get("disable-printing")
    }

    #[zbus(property, name = "disable-printing")]
    async fn set_disable_printing(
        &self,
        #[zbus(connection)] connection: &Connection,
        #[zbus(header)] header: Option<Header<'_>>,
        value: bool,
    ) -> fdo::Result<()> {
        self.set(connection, header, "disable-printing", value)
            .await
    }

    #[zbus(property, name = "disable-save-to-disk")]
    fn disable_save_to_disk(&self) -> bool {
        self.get("disable-save-to-disk")
    }

    #[zbus(property, name = "disable-save-to-disk")]
    async fn set_disable_save_to_disk(
        &self,
        #[zbus(connection)] connection: &Connection,
        #[zbus(header)] header: Option<Header<'_>>,
        value: bool,
    ) -> fdo::Result<()> {
        self.set(connection, header, "disable-save-to-disk", value)
            .await
    }

    #[zbus(property, name = "disable-application-handlers")]
    fn disable_application_handlers(&self) -> bool {
        self.get("disable-application-handlers")
    }

    #[zbus(property, name = "disable-application-handlers")]
    async fn set_disable_application_handlers(
        &self,
        #[zbus(connection)] connection: &Connection,
        #[zbus(header)] header: Option<Header<'_>>,
        value: bool,
    ) -> fdo::Result<()> {
        self.set(connection, header, "disable-application-handlers", value)
            .await
    }

    #[zbus(property, name = "disable-location")]
    fn disable_location(&self) -> bool {
        self.get("disable-location")
    }

    #[zbus(property, name = "disable-location")]
    async fn set_disable_location(
        &self,
        #[zbus(connection)] connection: &Connection,
        #[zbus(header)] header: Option<Header<'_>>,
        value: bool,
    ) -> fdo::Result<()> {
        self.set(connection, header, "disable-location", value)
            .await
    }

    #[zbus(property, name = "disable-camera")]
    fn disable_camera(&self) -> bool {
        self.get("disable-camera")
    }

    #[zbus(property, name = "disable-camera")]
    async fn set_disable_camera(
        &self,
        #[zbus(connection)] connection: &Connection,
        #[zbus(header)] header: Option<Header<'_>>,
        value: bool,
    ) -> fdo::Result<()> {
        self.set(connection, header, "disable-camera", value).await
    }

    #[zbus(property, name = "disable-microphone")]
    fn disable_microphone(&self) -> bool {
        self.get("disable-microphone")
    }

    #[zbus(property, name = "disable-microphone")]
    async fn set_disable_microphone(
        &self,
        #[zbus(connection)] connection: &Connection,
        #[zbus(header)] header: Option<Header<'_>>,
        value: bool,
    ) -> fdo::Result<()> {
        self.set(connection, header, "disable-microphone", value)
            .await
    }

    #[zbus(property, name = "disable-sound-output")]
    fn disable_sound_output(&self) -> bool {
        self.get("disable-sound-output")
    }

    #[zbus(property, name = "disable-sound-output")]
    async fn set_disable_sound_output(
        &self,
        #[zbus(connection)] connection: &Connection,
        #[zbus(header)] header: Option<Header<'_>>,
        value: bool,
    ) -> fdo::Result<()> {
        self.set(connection, header, "disable-sound-output", value)
            .await
    }
}

/// Tells xdg-desktop-portal what changed
pub(crate) async fn follow(connection: Connection, mut changes: mpsc::UnboundedReceiver<String>) {
    while let Some(key) = changes.recv().await {
        let Ok(lockdown) = connection
            .object_server()
            .interface::<_, Lockdown>(PATH)
            .await
        else {
            return;
        };
        let emitter = lockdown.signal_emitter();
        let lockdown = lockdown.get().await;
        let emitted = match key.as_str() {
            "disable-printing" => lockdown.disable_printing_changed(emitter).await,
            "disable-save-to-disk" => lockdown.disable_save_to_disk_changed(emitter).await,
            "disable-application-handlers" => {
                lockdown.disable_application_handlers_changed(emitter).await
            }
            "disable-location" => lockdown.disable_location_changed(emitter).await,
            "disable-camera" => lockdown.disable_camera_changed(emitter).await,
            "disable-microphone" => lockdown.disable_microphone_changed(emitter).await,
            "disable-sound-output" => lockdown.disable_sound_output_changed(emitter).await,
            _ => continue,
        };
        if let Err(error) = emitted {
            eprintln!("Could not announce that {key} changed: {error}");
        }
    }
}
