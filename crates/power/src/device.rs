// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! What UPower tells about one device with a power supply, without any D-Bus.

use std::time::Duration;

use zbus::zvariant::{OwnedValue, Value};

/// The `Type` of a UPower device
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DeviceKind {
    #[default]
    Unknown,
    LinePower,
    Battery,
    Ups,
    Monitor,
    Mouse,
    Keyboard,
    Pda,
    Phone,
    MediaPlayer,
    Tablet,
    Computer,
    GamingInput,
    Pen,
    Touchpad,
    Modem,
    Network,
    Headset,
    Speakers,
    Headphones,
    Video,
    OtherAudio,
    RemoteControl,
    Printer,
    Scanner,
    Camera,
    Wearable,
    Toy,
    Bluetooth,
}

impl DeviceKind {
    /// In the order of UPower's numbers, with the names it gives them
    const ALL: [(DeviceKind, &str); 29] = [
        (DeviceKind::Unknown, "unknown"),
        (DeviceKind::LinePower, "line-power"),
        (DeviceKind::Battery, "battery"),
        (DeviceKind::Ups, "ups"),
        (DeviceKind::Monitor, "monitor"),
        (DeviceKind::Mouse, "mouse"),
        (DeviceKind::Keyboard, "keyboard"),
        (DeviceKind::Pda, "pda"),
        (DeviceKind::Phone, "phone"),
        (DeviceKind::MediaPlayer, "media-player"),
        (DeviceKind::Tablet, "tablet"),
        (DeviceKind::Computer, "computer"),
        (DeviceKind::GamingInput, "gaming-input"),
        (DeviceKind::Pen, "pen"),
        (DeviceKind::Touchpad, "touchpad"),
        (DeviceKind::Modem, "modem"),
        (DeviceKind::Network, "network"),
        (DeviceKind::Headset, "headset"),
        (DeviceKind::Speakers, "speakers"),
        (DeviceKind::Headphones, "headphones"),
        (DeviceKind::Video, "video"),
        (DeviceKind::OtherAudio, "other-audio"),
        (DeviceKind::RemoteControl, "remote-control"),
        (DeviceKind::Printer, "printer"),
        (DeviceKind::Scanner, "scanner"),
        (DeviceKind::Camera, "camera"),
        (DeviceKind::Wearable, "wearable"),
        (DeviceKind::Toy, "toy"),
        (DeviceKind::Bluetooth, "bluetooth"),
    ];

    fn from_number(number: u32) -> DeviceKind {
        usize::try_from(number)
            .ok()
            .and_then(|index| Self::ALL.get(index))
            .map_or(DeviceKind::Unknown, |(kind, _)| *kind)
    }

    /// A name such as `mouse` or `gaming-input`
    pub fn nick(self) -> &'static str {
        Self::ALL
            .iter()
            .find(|(kind, _)| *kind == self)
            .map_or("unknown", |(_, nick)| nick)
    }
}

/// The `State` of a UPower device
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DeviceState {
    #[default]
    Unknown,
    Charging,
    Discharging,
    Empty,
    FullyCharged,
    PendingCharge,
    PendingDischarge,
}

impl DeviceState {
    fn from_number(number: u32) -> DeviceState {
        match number {
            1 => DeviceState::Charging,
            2 => DeviceState::Discharging,
            3 => DeviceState::Empty,
            4 => DeviceState::FullyCharged,
            5 => DeviceState::PendingCharge,
            6 => DeviceState::PendingDischarge,
            _ => DeviceState::Unknown,
        }
    }

    /// Whether it is plugged in: charging, full or waiting to charge
    pub fn on_mains(self) -> bool {
        matches!(
            self,
            DeviceState::Charging | DeviceState::FullyCharged | DeviceState::PendingCharge
        )
    }
}

/// The `WarningLevel` of a UPower device, from the least to the most urgent.
/// What counts as low is up to `UPower.conf`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum WarningLevel {
    #[default]
    Unknown,
    None,
    /// Only for UPSes
    Discharging,
    Low,
    Critical,
    /// UPower is about to take its critical action
    Action,
}

impl WarningLevel {
    fn from_number(number: u32) -> WarningLevel {
        match number {
            1 => WarningLevel::None,
            2 => WarningLevel::Discharging,
            3 => WarningLevel::Low,
            4 => WarningLevel::Critical,
            5 => WarningLevel::Action,
            _ => WarningLevel::Unknown,
        }
    }
}

/// The `BatteryLevel` of a UPower device, of those that only tell roughly how
/// charged they are
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BatteryLevel {
    #[default]
    Unknown,
    /// The percentage is exact, so there is no rough level
    None,
    Low,
    Critical,
    Normal,
    High,
    Full,
}

impl BatteryLevel {
    fn from_number(number: u32) -> BatteryLevel {
        match number {
            1 => BatteryLevel::None,
            3 => BatteryLevel::Low,
            4 => BatteryLevel::Critical,
            6 => BatteryLevel::Normal,
            7 => BatteryLevel::High,
            8 => BatteryLevel::Full,
            _ => BatteryLevel::Unknown,
        }
    }

    /// A name such as `low`, empty when there is no rough level
    pub fn nick(self) -> &'static str {
        match self {
            BatteryLevel::Unknown | BatteryLevel::None => "",
            BatteryLevel::Low => "low",
            BatteryLevel::Critical => "critical",
            BatteryLevel::Normal => "normal",
            BatteryLevel::High => "high",
            BatteryLevel::Full => "full",
        }
    }
}

/// A device of `org.freedesktop.UPower.Device`
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Device {
    /// Its object path, which identifies it while it is there
    pub path: String,
    pub kind: DeviceKind,
    pub state: DeviceState,
    pub warning: WarningLevel,
    pub battery_level: BatteryLevel,
    /// Whether it powers the computer, unlike a peripheral
    pub power_supply: bool,
    pub present: bool,
    /// From 0 to 100; see [`Device::percentage`]
    pub raw_percentage: f64,
    pub model: String,
    pub vendor: String,
    /// None when not known
    pub time_to_empty: Option<Duration>,
    pub time_to_full: Option<Duration>,
}

impl Device {
    pub fn new(path: impl Into<String>) -> Device {
        Device {
            path: path.into(),
            ..Device::default()
        }
    }

    /// Takes properties of the device, all or only the ones that changed.
    /// Others, and values of another type, are ignored.
    pub fn apply<'a>(&mut self, properties: impl IntoIterator<Item = (&'a str, &'a Value<'a>)>) {
        let number = |value: &Value<'_>| u32::try_from(value).ok();
        let boolean = |value: &Value<'_>| bool::try_from(value).ok();
        let text = |value: &Value<'_>| <&str>::try_from(value).ok().map(str::to_owned);
        let time = |value: &Value<'_>| {
            let seconds = u64::try_from(i64::try_from(value).ok()?).ok()?;
            Some((seconds > 0).then(|| Duration::from_secs(seconds)))
        };
        for (name, value) in properties {
            match name {
                "Type" => set(&mut self.kind, number(value).map(DeviceKind::from_number)),
                "State" => set(&mut self.state, number(value).map(DeviceState::from_number)),
                "WarningLevel" => set(
                    &mut self.warning,
                    number(value).map(WarningLevel::from_number),
                ),
                "BatteryLevel" => set(
                    &mut self.battery_level,
                    number(value).map(BatteryLevel::from_number),
                ),
                "PowerSupply" => set(&mut self.power_supply, boolean(value)),
                "IsPresent" => set(&mut self.present, boolean(value)),
                "Percentage" => set(&mut self.raw_percentage, f64::try_from(value).ok()),
                "Model" => set(&mut self.model, text(value)),
                "Vendor" => set(&mut self.vendor, text(value)),
                "TimeToEmpty" => set(&mut self.time_to_empty, time(value)),
                "TimeToFull" => set(&mut self.time_to_full, time(value)),
                _ => {}
            }
        }
    }

    pub(crate) fn apply_all(&mut self, properties: &std::collections::HashMap<String, OwnedValue>) {
        self.apply(
            properties
                .iter()
                .map(|(name, value)| (name.as_str(), &**value)),
        );
    }

    /// The charge from 0 to 100, or None when the device only tells a rough
    /// [`BatteryLevel`], and the number means nothing
    pub fn percentage(&self) -> Option<f64> {
        matches!(
            self.battery_level,
            BatteryLevel::Unknown | BatteryLevel::None
        )
        .then_some(self.raw_percentage)
    }
}

fn set<T>(field: &mut T, value: Option<T>) {
    if let Some(value) = value {
        *field = value;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn properties_are_applied_as_they_come() {
        let mut device = Device::new("/mouse");
        let values = [
            ("Type", Value::from(5u32)),
            ("State", Value::from(2u32)),
            ("WarningLevel", Value::from(3u32)),
            ("BatteryLevel", Value::from(1u32)),
            ("PowerSupply", Value::from(false)),
            ("IsPresent", Value::from(true)),
            ("Percentage", Value::from(12.0)),
            ("Model", Value::from("MX")),
            ("Vendor", Value::from("Logitech")),
            ("TimeToEmpty", Value::from(600i64)),
            ("TimeToFull", Value::from(0i64)),
        ];
        device.apply(values.iter().map(|(name, value)| (*name, value)));
        assert_eq!(
            device,
            Device {
                path: "/mouse".into(),
                kind: DeviceKind::Mouse,
                state: DeviceState::Discharging,
                warning: WarningLevel::Low,
                battery_level: BatteryLevel::None,
                power_supply: false,
                present: true,
                raw_percentage: 12.0,
                model: "MX".into(),
                vendor: "Logitech".into(),
                time_to_empty: Some(Duration::from_secs(600)),
                time_to_full: None,
            }
        );
        assert_eq!(device.percentage(), Some(12.0));

        // A change names only what changed, and another type is ignored
        let (level, text) = (Value::from(4u32), Value::from("high"));
        device.apply([("WarningLevel", &level), ("Type", &text)]);
        assert_eq!(device.warning, WarningLevel::Critical);
        assert_eq!(device.kind, DeviceKind::Mouse);
    }

    #[test]
    fn a_rough_level_leaves_no_percentage() {
        let mut device = Device::new("/mouse");
        let (full, percentage) = (Value::from(8u32), Value::from(100.0));
        device.apply([("BatteryLevel", &full), ("Percentage", &percentage)]);
        assert_eq!(device.battery_level.nick(), "full");
        assert_eq!(device.percentage(), None);
    }

    #[test]
    fn kinds_and_levels_follow_upower_numbers() {
        assert_eq!(DeviceKind::from_number(3), DeviceKind::Ups);
        assert_eq!(DeviceKind::from_number(17), DeviceKind::Headset);
        assert_eq!(DeviceKind::from_number(28), DeviceKind::Bluetooth);
        assert_eq!(DeviceKind::from_number(99), DeviceKind::Unknown);
        assert_eq!(DeviceKind::GamingInput.nick(), "gaming-input");
        assert!(WarningLevel::Action > WarningLevel::Critical);
        assert!(WarningLevel::Low > WarningLevel::Discharging);
        assert!(WarningLevel::Discharging > WarningLevel::None);
    }
}
