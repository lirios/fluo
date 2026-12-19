// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! Warnings about batteries that run out: of the computer, of UPSes and of
//! peripherals, shown as notifications.
//!
//! UPower decides what "low" is, and takes the critical action itself, so this
//! only warns. The session does it, as it is there for as long as the session
//! lasts, also while the shell, which shows the notifications, restarts.

#[cfg(test)]
mod tests;

use std::{
    collections::{BTreeMap, HashMap},
    time::Duration,
};

use fluo_power::{CriticalAction, Device, DeviceKind, Devices, WarningLevel, watch_devices};
use futures_util::StreamExt;
use zbus::{
    Connection, fdo, proxy,
    proxy::{CacheProperties, MethodFlags},
    zvariant::Value,
};

const SERVER: &str = "org.freedesktop.Notifications";
/// How long a notification server gets to answer
const TIMEOUT: Duration = Duration::from_secs(5);
/// The reason of `NotificationClosed` for one that the user dismissed
const DISMISSED: u32 = 2;

#[proxy(
    interface = "org.freedesktop.Notifications",
    default_service = "org.freedesktop.Notifications",
    default_path = "/org/freedesktop/Notifications"
)]
trait Notifications {
    #[zbus(signal)]
    fn notification_closed(&self, id: u32, reason: u32) -> zbus::Result<()>;
}

/// What a notification says
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Warning {
    pub(crate) summary: String,
    pub(crate) body: String,
    pub(crate) icon: &'static str,
    pub(crate) urgency: u8,
}

/// What to do about the notification of a device, named by its object path
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Change {
    /// Shows it, in place of an earlier one
    Show(String, Warning),
    Close(String),
}

/// What a device is to the computer
#[derive(Clone, Copy, PartialEq, Eq)]
enum Subject {
    /// Its own battery
    Computer,
    Ups,
    Peripheral,
}

/// The devices to warn about. The computer's batteries count as one, which
/// `DisplayDevice` is, unless a UPS takes that over.
fn subjects(devices: &Devices) -> Vec<(&Device, Subject)> {
    let composite = devices
        .display
        .as_ref()
        .filter(|device| device.kind == DeviceKind::Battery && device.present);
    let mut subjects: Vec<_> = composite
        .into_iter()
        .map(|device| (device, Subject::Computer))
        .collect();
    subjects.extend(devices.batteries().filter_map(|device| {
        let subject = match device.kind {
            DeviceKind::Ups => Subject::Ups,
            DeviceKind::Battery if device.power_supply => {
                composite.is_none().then_some(Subject::Computer)?
            }
            _ if !device.power_supply => Subject::Peripheral,
            _ => return None,
        };
        Some((device, subject))
    }));
    subjects
}

/// The highest level each device was warned about, so that it is warned once
#[derive(Default)]
pub(crate) struct Warnings {
    warned: BTreeMap<String, WarningLevel>,
}

impl Warnings {
    /// What changes now that the devices are as given
    pub(crate) fn update(&mut self, devices: &Devices) -> Vec<Change> {
        // UPower restarting is no reason to warn again
        if !devices.available {
            return Vec::new();
        }
        let subjects = subjects(devices);
        let mut changes = Vec::new();
        self.warned.retain(|path, _| {
            let there = subjects.iter().any(|(device, _)| device.path == *path);
            if !there {
                changes.push(Change::Close(path.clone()));
            }
            there
        });
        for (device, subject) in subjects {
            let level = device.warning;
            if device.state.on_mains() || level == WarningLevel::None {
                if self.warned.remove(&device.path).is_some() {
                    changes.push(Change::Close(device.path.clone()));
                }
                continue;
            }
            // Only a UPS warns as soon as it discharges
            let lowest = match subject {
                Subject::Ups => WarningLevel::Discharging,
                _ => WarningLevel::Low,
            };
            if level < lowest || self.warned.get(&device.path) >= Some(&level) {
                continue;
            }
            self.warned.insert(device.path.clone(), level);
            changes.push(Change::Show(
                device.path.clone(),
                warning(device, subject, level, devices.critical_action),
            ));
        }
        changes
    }
}

/// What the computer does when its battery or UPS runs out
fn action_phrase(action: CriticalAction) -> Option<&'static str> {
    Some(match action {
        CriticalAction::Hibernate => "hibernate",
        CriticalAction::HybridSleep => "go into hybrid sleep",
        CriticalAction::PowerOff => "power off",
        CriticalAction::Suspend => "suspend",
        CriticalAction::Unknown => return None,
    })
}

/// The model of a peripheral, or else what it is, such as "Gaming input"
fn peripheral_name(device: &Device) -> String {
    if !device.model.is_empty() {
        return device.model.clone();
    }
    let kind = match device.kind {
        DeviceKind::Unknown | DeviceKind::Battery => "device",
        kind => kind.nick(),
    };
    let mut name = kind.replace('-', " ");
    name[..1].make_ascii_uppercase();
    name
}

/// How much is left, as far as the device tells
fn remaining(device: &Device) -> Option<String> {
    let percentage = device.percentage()?.round();
    let minutes = device
        .time_to_empty
        .map(|time| (time.as_secs() + 30) / 60)
        .filter(|minutes| *minutes > 0);
    Some(match minutes {
        Some(1) => format!("{percentage}% remaining, about 1 minute."),
        Some(minutes) => format!("{percentage}% remaining, about {minutes} minutes."),
        None => format!("{percentage}% remaining."),
    })
}

fn warning(
    device: &Device,
    subject: Subject,
    level: WarningLevel,
    action: CriticalAction,
) -> Warning {
    let name = match subject {
        Subject::Computer => "Battery".to_owned(),
        Subject::Ups => "UPS".to_owned(),
        Subject::Peripheral => format!("{} battery", peripheral_name(device)),
    };
    let (summary, icon) = match level {
        WarningLevel::Discharging => ("Running on UPS power".to_owned(), "battery"),
        WarningLevel::Critical => (format!("{name} critically low"), "battery-caution"),
        WarningLevel::Action => (format!("{name} almost empty"), "battery-empty"),
        _ => (format!("{name} low"), "battery-low"),
    };

    let mut body: Vec<String> = remaining(device).into_iter().collect();
    match (subject, level) {
        (Subject::Peripheral, _) => body.push("Charge it or change its batteries.".into()),
        (_, WarningLevel::Action) => {
            if let Some(action) = action_phrase(action) {
                body.push(format!("The computer is about to {action}."));
            }
        }
        (_, WarningLevel::Critical) => {
            if let Some(action) = action_phrase(action) {
                let source = if subject == Subject::Ups {
                    "UPS"
                } else {
                    "battery"
                };
                body.push(format!(
                    "The computer will {action} when the {source} runs out."
                ));
            }
        }
        _ => {}
    }

    Warning {
        summary,
        body: body.join(" "),
        icon,
        urgency: if level >= WarningLevel::Critical {
            2
        } else {
            1
        },
    }
}

struct Shown {
    warning: Warning,
    /// What the server calls it, while it has it
    id: Option<u32>,
    /// The user saw it off, so no server is to get it again
    dismissed: bool,
}

/// Keeps the notifications of the warnings in the notification server, which
/// may not be there yet, or be replaced
struct Notifier {
    server: NotificationsProxy<'static>,
    outstanding: BTreeMap<String, Shown>,
}

impl Notifier {
    async fn apply(&mut self, change: Change) {
        match change {
            Change::Show(key, warning) => {
                let id = self.outstanding.get(&key).and_then(|shown| shown.id);
                let shown = Shown {
                    warning,
                    id,
                    dismissed: false,
                };
                self.outstanding.insert(key.clone(), shown);
                self.send(&key).await;
            }
            Change::Close(key) => {
                if let Some(id) = self.outstanding.remove(&key).and_then(|shown| shown.id) {
                    self.call::<_, ()>("CloseNotification", &(id,)).await;
                }
            }
        }
    }

    /// Calls the server, if there is one: none is started for this
    async fn call<B, R>(&self, method: &str, body: &B) -> Option<R>
    where
        B: serde::Serialize + zbus::zvariant::DynamicType,
        R: serde::de::DeserializeOwned + zbus::zvariant::Type,
    {
        let call = self.server.inner().call_with_flags::<_, _, R>(
            method,
            MethodFlags::NoAutoStart.into(),
            body,
        );
        match tokio::time::timeout(TIMEOUT, call).await {
            Ok(Ok(reply)) => reply,
            // There is no server, which is waited for
            Ok(Err(zbus::Error::MethodError(name, ..)))
                if name.ends_with(".ServiceUnknown") || name.ends_with(".NameHasNoOwner") =>
            {
                None
            }
            Ok(Err(error)) => {
                eprintln!("Could not {method} a battery warning: {error}");
                None
            }
            Err(_) => {
                eprintln!("The notification server did not answer {method}");
                None
            }
        }
    }

    async fn send(&mut self, key: &str) {
        let Some(shown) = self.outstanding.get(key) else {
            return;
        };
        let warning = &shown.warning;
        let hints = HashMap::from([("urgency", Value::from(warning.urgency))]);
        let body = (
            "Power",
            shown.id.unwrap_or(0),
            warning.icon,
            warning.summary.as_str(),
            warning.body.as_str(),
            Vec::<&str>::new(),
            hints,
            -1i32,
        );
        let id: Option<u32> = self.call("Notify", &body).await;
        if let (Some(id), Some(shown)) = (id, self.outstanding.get_mut(key)) {
            shown.id = Some(id);
        }
    }

    async fn owner_changed(&mut self, signal: fdo::NameOwnerChanged) {
        let Ok(args) = signal.args() else {
            return;
        };
        // What the old server had went with it
        if args.old_owner().is_some() {
            for shown in self.outstanding.values_mut() {
                shown.id = None;
            }
        }
        if args.new_owner().is_some() {
            let keys: Vec<String> = self
                .outstanding
                .iter()
                .filter(|(_, shown)| !shown.dismissed)
                .map(|(key, _)| key.clone())
                .collect();
            for key in keys {
                self.send(&key).await;
            }
        }
    }

    fn closed(&mut self, id: u32, reason: u32) {
        for shown in self.outstanding.values_mut() {
            if shown.id == Some(id) {
                shown.id = None;
                shown.dismissed = reason == DISMISSED;
            }
        }
    }
}

/// Warns about the batteries for as long as the session lasts, with
/// notifications on the session bus
pub(crate) async fn watch(session: Connection) {
    if let Err(error) = run(session).await {
        eprintln!("Not warning about low batteries: {error}");
    }
}

async fn run(session: Connection) -> zbus::Result<()> {
    let system = Connection::system().await?;
    // Both before anything is sent, so that no server is missed
    let mut owners = fdo::DBusProxy::new(&session)
        .await?
        .receive_name_owner_changed_with_args(&[(0, SERVER)])
        .await?;
    let server = NotificationsProxy::builder(&session)
        .cache_properties(CacheProperties::No)
        .build()
        .await?;
    let mut closed = server.receive_notification_closed().await?;
    let mut devices = watch_devices(&system).await?;

    let mut warnings = Warnings::default();
    let mut notifier = Notifier {
        server,
        outstanding: BTreeMap::new(),
    };
    loop {
        tokio::select! {
            Some(devices) = devices.next() => {
                for change in warnings.update(&devices) {
                    notifier.apply(change).await;
                }
            }
            Some(signal) = owners.next() => notifier.owner_changed(signal).await,
            Some(signal) = closed.next() => {
                if let Ok(args) = signal.args() {
                    notifier.closed(args.id, args.reason);
                }
            }
            else => return Ok(()),
        }
    }
}
