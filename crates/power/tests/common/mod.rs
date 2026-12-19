// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! A mock UPower with devices, and a mock power profiles service, for the tests
//! of this crate, of the session and of the QML modules.

// Each test binary uses only some of them
#![allow(dead_code)]

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use zbus::{
    Connection, fdo, interface,
    object_server::SignalEmitter,
    zvariant::{OwnedObjectPath, OwnedValue, Value},
};

pub const UPOWER_NAME: &str = "org.freedesktop.UPower";
const UPOWER_PATH: &str = "/org/freedesktop/UPower";
const PROFILES_NAME: &str = "org.freedesktop.UPower.PowerProfiles";
const PROFILES_PATH: &str = "/org/freedesktop/UPower/PowerProfiles";

#[derive(Clone)]
pub struct Device {
    pub kind: u32,
    pub state: u32,
    pub warning: u32,
    pub battery_level: u32,
    pub percentage: f64,
    pub power_supply: bool,
    pub model: &'static str,
}

impl Device {
    /// A battery of the computer, discharging
    pub fn battery() -> Device {
        Device {
            kind: 2,
            state: 2,
            warning: 1,
            battery_level: 1,
            percentage: 80.0,
            power_supply: true,
            model: "Internal",
        }
    }

    pub fn mouse() -> Device {
        Device {
            kind: 5,
            power_supply: false,
            model: "MX Mouse",
            ..Device::battery()
        }
    }
}

#[interface(name = "org.freedesktop.UPower.Device")]
impl Device {
    #[zbus(property, name = "Type")]
    fn kind(&self) -> u32 {
        self.kind
    }

    #[zbus(property)]
    fn state(&self) -> u32 {
        self.state
    }

    #[zbus(property)]
    fn warning_level(&self) -> u32 {
        self.warning
    }

    #[zbus(property)]
    fn battery_level(&self) -> u32 {
        self.battery_level
    }

    #[zbus(property)]
    fn percentage(&self) -> f64 {
        self.percentage
    }

    #[zbus(property)]
    fn power_supply(&self) -> bool {
        self.power_supply
    }

    #[zbus(property)]
    fn is_present(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn model(&self) -> String {
        self.model.into()
    }
}

struct Daemon {
    paths: Arc<Mutex<Vec<OwnedObjectPath>>>,
    critical_action: &'static str,
}

#[interface(name = "org.freedesktop.UPower")]
impl Daemon {
    fn enumerate_devices(&self) -> Vec<OwnedObjectPath> {
        self.paths.lock().unwrap().clone()
    }

    fn get_critical_action(&self) -> String {
        self.critical_action.into()
    }

    #[zbus(property)]
    fn on_battery(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn lid_is_present(&self) -> bool {
        false
    }

    #[zbus(property)]
    fn lid_is_closed(&self) -> bool {
        false
    }

    #[zbus(signal)]
    async fn device_added(emitter: &SignalEmitter<'_>, path: OwnedObjectPath) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn device_removed(emitter: &SignalEmitter<'_>, path: OwnedObjectPath)
    -> zbus::Result<()>;
}

pub fn device_path(name: &str) -> String {
    format!("{UPOWER_PATH}/devices/{name}")
}

/// UPower on a connection of its own to a bus
pub struct MockUPower {
    pub connection: Connection,
    paths: Arc<Mutex<Vec<OwnedObjectPath>>>,
}

impl MockUPower {
    /// Serves the daemon with these devices, one of which may be
    /// `DisplayDevice`, and takes its name
    pub async fn start(
        connection: Connection,
        critical_action: &'static str,
        devices: &[(&str, Device)],
    ) -> MockUPower {
        let mock = MockUPower {
            connection,
            paths: Arc::default(),
        };
        mock.connection
            .object_server()
            .at(
                UPOWER_PATH,
                Daemon {
                    paths: mock.paths.clone(),
                    critical_action,
                },
            )
            .await
            .unwrap();
        for (name, device) in devices {
            mock.put(name, device.clone()).await;
        }
        mock.connection.request_name(UPOWER_NAME).await.unwrap();
        mock
    }

    async fn put(&self, name: &str, device: Device) {
        let path = device_path(name);
        self.connection
            .object_server()
            .at(path.clone(), device)
            .await
            .unwrap();
        if name != "DisplayDevice" {
            self.paths
                .lock()
                .unwrap()
                .push(OwnedObjectPath::try_from(path).unwrap());
        }
    }

    /// Plugs a device in
    pub async fn add(&self, name: &str, device: Device) {
        self.put(name, device).await;
        let path = OwnedObjectPath::try_from(device_path(name)).unwrap();
        let emitter = SignalEmitter::new(&self.connection, UPOWER_PATH).unwrap();
        Daemon::device_added(&emitter, path).await.unwrap();
    }

    pub async fn remove(&self, name: &str) {
        let path = OwnedObjectPath::try_from(device_path(name)).unwrap();
        self.paths.lock().unwrap().retain(|other| *other != path);
        self.connection
            .object_server()
            .remove::<Device, _>(device_path(name))
            .await
            .unwrap();
        let emitter = SignalEmitter::new(&self.connection, UPOWER_PATH).unwrap();
        Daemon::device_removed(&emitter, path).await.unwrap();
    }

    /// Changes a device, and says so in one signal
    pub async fn change(&self, name: &str, change: impl FnOnce(&mut Device)) {
        let object = self
            .connection
            .object_server()
            .interface::<_, Device>(device_path(name))
            .await
            .unwrap();
        let changed = {
            let mut device = object.get_mut().await;
            change(&mut device);
            HashMap::from([
                ("State", Value::from(device.state)),
                ("WarningLevel", Value::from(device.warning)),
                ("Percentage", Value::from(device.percentage)),
            ])
        };
        fdo::Properties::properties_changed(
            object.signal_emitter(),
            "org.freedesktop.UPower.Device".try_into().unwrap(),
            changed,
            Vec::<&str>::new().into(),
        )
        .await
        .unwrap();
    }

    /// Leaves the bus, as when the daemon stops
    pub async fn stop(&self) {
        self.connection.release_name(UPOWER_NAME).await.unwrap();
    }
}

struct Profiles {
    active: String,
    degraded: String,
    /// What `Set` was called with
    asked: Arc<Mutex<Vec<String>>>,
}

#[interface(name = "org.freedesktop.UPower.PowerProfiles")]
impl Profiles {
    #[zbus(property)]
    fn active_profile(&self) -> String {
        self.active.clone()
    }

    #[zbus(property)]
    fn set_active_profile(&mut self, profile: String) -> fdo::Result<()> {
        self.asked.lock().unwrap().push(profile.clone());
        // Stands for a profile that polkit refuses
        if profile == "performance" {
            return Err(fdo::Error::AccessDenied("Not allowed".into()));
        }
        self.active = profile;
        Ok(())
    }

    #[zbus(property)]
    fn profiles(&self) -> Vec<HashMap<String, OwnedValue>> {
        ["power-saver", "balanced", "performance"]
            .into_iter()
            .map(|name| {
                HashMap::from([(
                    "Profile".to_owned(),
                    Value::from(name).try_to_owned().unwrap(),
                )])
            })
            .collect()
    }

    #[zbus(property)]
    fn performance_degraded(&self) -> String {
        self.degraded.clone()
    }
}

/// The power profiles service on a connection of its own to a bus
pub struct MockProfiles {
    pub connection: Connection,
    pub asked: Arc<Mutex<Vec<String>>>,
}

impl MockProfiles {
    pub async fn start(connection: Connection) -> MockProfiles {
        let asked = Arc::<Mutex<Vec<String>>>::default();
        connection
            .object_server()
            .at(
                PROFILES_PATH,
                Profiles {
                    active: "balanced".into(),
                    degraded: String::new(),
                    asked: asked.clone(),
                },
            )
            .await
            .unwrap();
        connection.request_name(PROFILES_NAME).await.unwrap();
        MockProfiles { connection, asked }
    }

    /// Says why performance is lower than it should be
    pub async fn degrade(&self, reason: &str) {
        let object = self
            .connection
            .object_server()
            .interface::<_, Profiles>(PROFILES_PATH)
            .await
            .unwrap();
        let mut profiles = object.get_mut().await;
        profiles.degraded = reason.into();
        profiles
            .performance_degraded_changed(object.signal_emitter())
            .await
            .unwrap();
    }

    pub async fn stop(&self) {
        self.connection.release_name(PROFILES_NAME).await.unwrap();
    }
}
