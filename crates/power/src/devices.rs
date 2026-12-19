// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! Following UPower's devices.

use std::collections::HashMap;

use futures_util::{Stream, StreamExt, stream};
use zbus::{
    Connection, MatchRule, Message, MessageStream, fdo,
    message::Type,
    zvariant::{OwnedObjectPath, OwnedValue},
};

use crate::{Device, DeviceKind};

const UPOWER_NAME: &str = "org.freedesktop.UPower";
const UPOWER_PATH: &str = "/org/freedesktop/UPower";
const DEVICE_INTERFACE: &str = "org.freedesktop.UPower.Device";
const DEVICES_PATH: &str = "/org/freedesktop/UPower/devices/";
/// The composite of the computer's batteries, which is not enumerated
pub const DISPLAY_DEVICE_PATH: &str = "/org/freedesktop/UPower/devices/DisplayDevice";

/// How many signals may wait while the devices are being read
const QUEUE: usize = 256;

/// What UPower does when the computer's battery is about to run out
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CriticalAction {
    #[default]
    Unknown,
    Hibernate,
    HybridSleep,
    PowerOff,
    Suspend,
}

impl CriticalAction {
    fn parse(name: &str) -> CriticalAction {
        match name {
            "Hibernate" => CriticalAction::Hibernate,
            "HybridSleep" => CriticalAction::HybridSleep,
            "PowerOff" => CriticalAction::PowerOff,
            "Suspend" => CriticalAction::Suspend,
            _ => CriticalAction::Unknown,
        }
    }
}

/// The devices UPower knows of
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Devices {
    /// Whether the daemon listed its devices
    pub available: bool,
    /// What stands for the computer's own power supply
    pub display: Option<Device>,
    /// Every other device, by object path
    pub devices: Vec<Device>,
    pub critical_action: CriticalAction,
}

impl Devices {
    /// The devices that have a battery which is there
    pub fn batteries(&self) -> impl Iterator<Item = &Device> {
        self.devices.iter().filter(|device| match device.kind {
            DeviceKind::LinePower => false,
            // An empty battery bay
            DeviceKind::Battery | DeviceKind::Ups => device.present,
            _ => true,
        })
    }

    fn insert(&mut self, device: Device) {
        if device.path == DISPLAY_DEVICE_PATH {
            self.display = Some(device);
            return;
        }
        match self
            .devices
            .binary_search_by(|other| other.path.cmp(&device.path))
        {
            Ok(index) => self.devices[index] = device,
            Err(index) => self.devices.insert(index, device),
        }
    }

    fn get_mut(&mut self, path: &str) -> Option<&mut Device> {
        if path == DISPLAY_DEVICE_PATH {
            return self.display.as_mut();
        }
        self.devices.iter_mut().find(|device| device.path == path)
    }

    fn remove(&mut self, path: &str) {
        self.devices.retain(|device| device.path != path);
    }
}

enum Input {
    Owner(fdo::NameOwnerChanged),
    Signal(Message),
}

struct Watcher {
    connection: Connection,
    devices: Devices,
}

impl Watcher {
    async fn call<B: serde::Serialize + zbus::zvariant::DynamicType>(
        &self,
        path: &str,
        interface: &str,
        method: &str,
        body: &B,
    ) -> zbus::Result<Message> {
        self.connection
            .call_method(Some(UPOWER_NAME), path, Some(interface), method, body)
            .await
    }

    /// Reads a device, or None when it is gone already
    async fn read(&self, path: &str) -> Option<Device> {
        let reply = self
            .call(
                path,
                "org.freedesktop.DBus.Properties",
                "GetAll",
                &DEVICE_INTERFACE,
            )
            .await
            .ok()?;
        let properties: HashMap<String, OwnedValue> = reply.body().deserialize().ok()?;
        let mut device = Device::new(path);
        device.apply_all(&properties);
        Some(device)
    }

    /// Reads everything again
    async fn refresh(&mut self) {
        self.devices = Devices::default();
        let paths: Option<Vec<OwnedObjectPath>> = self
            .call(UPOWER_PATH, UPOWER_NAME, "EnumerateDevices", &())
            .await
            .ok()
            .and_then(|reply| reply.body().deserialize().ok());
        let Some(paths) = paths else {
            return;
        };
        self.devices.available = true;
        self.devices.critical_action = self
            .call(UPOWER_PATH, UPOWER_NAME, "GetCriticalAction", &())
            .await
            .ok()
            .and_then(|reply| reply.body().deserialize::<String>().ok())
            .map_or(CriticalAction::Unknown, |name| CriticalAction::parse(&name));
        self.devices.display = self.read(DISPLAY_DEVICE_PATH).await;
        for path in paths {
            if let Some(device) = self.read(path.as_str()).await {
                self.devices.insert(device);
            }
        }
    }

    async fn owner_changed(&mut self, signal: fdo::NameOwnerChanged) {
        let Ok(args) = signal.args() else {
            return;
        };
        if args.name().as_str() != UPOWER_NAME {
            return;
        }
        if args.new_owner().is_none() {
            self.devices = Devices::default();
        } else {
            self.refresh().await;
        }
    }

    async fn signal(&mut self, message: Message) {
        let header = message.header();
        let (Some(path), Some(interface), Some(member)) =
            (header.path(), header.interface(), header.member())
        else {
            return;
        };
        match (interface.as_str(), member.as_str()) {
            (UPOWER_NAME, "DeviceAdded") => {
                if let Ok(path) = message.body().deserialize::<OwnedObjectPath>()
                    && let Some(device) = self.read(path.as_str()).await
                {
                    self.devices.available = true;
                    self.devices.insert(device);
                }
            }
            (UPOWER_NAME, "DeviceRemoved") => {
                if let Ok(path) = message.body().deserialize::<OwnedObjectPath>() {
                    self.devices.remove(path.as_str());
                }
            }
            ("org.freedesktop.DBus.Properties", "PropertiesChanged")
                if path.as_str().starts_with(DEVICES_PATH) =>
            {
                let body = message.body();
                let Ok((changed_interface, changed, invalidated)) =
                    body.deserialize::<(&str, HashMap<String, OwnedValue>, Vec<String>)>()
                else {
                    return;
                };
                if changed_interface != DEVICE_INTERFACE {
                    return;
                }
                if !invalidated.is_empty() {
                    if let Some(device) = self.read(path.as_str()).await {
                        self.devices.insert(device);
                    }
                } else if let Some(device) = self.devices.get_mut(path.as_str()) {
                    device.apply_all(&changed);
                }
            }
            _ => {}
        }
    }
}

/// Follows UPower's devices, on an executor of the caller's.
///
/// The stream gives all of them, now and whenever one changes, starting with
/// the first answer: nothing comes while UPower is not there.
pub async fn watch_devices(
    connection: &Connection,
) -> zbus::Result<impl Stream<Item = Devices> + Send + Unpin + 'static> {
    // Subscribed before reading, so that no change is missed
    let owners = fdo::DBusProxy::new(connection)
        .await?
        .receive_name_owner_changed_with_args(&[(0, UPOWER_NAME)])
        .await?;
    let rule = MatchRule::builder()
        .msg_type(Type::Signal)
        .sender(UPOWER_NAME)?
        .path_namespace(UPOWER_PATH)?
        .build();
    let signals = MessageStream::for_match_rule(rule, connection, Some(QUEUE)).await?;
    let inputs = stream::select(
        owners.map(Input::Owner),
        signals.filter_map(async |message| message.ok().map(Input::Signal)),
    )
    .boxed();

    let watcher = Watcher {
        connection: connection.clone(),
        devices: Devices::default(),
    };
    let state = (watcher, inputs, Devices::default(), false);
    Ok(
        stream::unfold(state, async |(mut watcher, mut inputs, last, read)| {
            if !read {
                watcher.refresh().await;
            }
            loop {
                if watcher.devices != last {
                    let devices = watcher.devices.clone();
                    return Some((devices.clone(), (watcher, inputs, devices, true)));
                }
                match inputs.next().await? {
                    Input::Owner(signal) => watcher.owner_changed(signal).await,
                    Input::Signal(message) => watcher.signal(message).await,
                }
            }
        })
        .boxed(),
    )
}
