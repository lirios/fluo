// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

use std::time::Duration;

use fluo_power::{BatteryLevel, DeviceState};

use super::*;

const DISPLAY: &str = "/org/freedesktop/UPower/devices/DisplayDevice";

fn device(path: &str, kind: DeviceKind, warning: WarningLevel) -> Device {
    Device {
        kind,
        warning,
        state: DeviceState::Discharging,
        battery_level: BatteryLevel::None,
        power_supply: matches!(kind, DeviceKind::Battery | DeviceKind::Ups),
        present: true,
        raw_percentage: 10.0,
        ..Device::new(path)
    }
}

fn devices(display: Option<Device>, others: &[Device]) -> Devices {
    Devices {
        available: true,
        display,
        devices: others.to_vec(),
        critical_action: CriticalAction::Hibernate,
    }
}

fn laptop(warning: WarningLevel) -> Devices {
    devices(
        Some(device(DISPLAY, DeviceKind::Battery, warning)),
        &[device("/BAT0", DeviceKind::Battery, warning)],
    )
}

/// The paths and summaries of what is shown, and the paths of what is closed
fn told(changes: Vec<Change>) -> Vec<String> {
    changes
        .into_iter()
        .map(|change| match change {
            Change::Show(path, warning) => format!("{path}: {}", warning.summary),
            Change::Close(path) => format!("close {path}"),
        })
        .collect()
}

fn shown(changes: Vec<Change>) -> Warning {
    match changes.into_iter().next() {
        Some(Change::Show(_, warning)) => warning,
        other => panic!("{other:?}"),
    }
}

#[test]
fn each_level_is_warned_about_once_until_it_charges() {
    let mut warnings = Warnings::default();
    let mut at = |level| told(warnings.update(&laptop(level)));
    assert!(at(WarningLevel::None).is_empty());
    assert_eq!(at(WarningLevel::Low), [format!("{DISPLAY}: Battery low")]);
    assert!(at(WarningLevel::Low).is_empty());
    assert_eq!(
        at(WarningLevel::Critical),
        [format!("{DISPLAY}: Battery critically low")]
    );
    // Back and forth around a threshold
    assert!(at(WarningLevel::Low).is_empty());
    assert!(at(WarningLevel::Unknown).is_empty());
    assert!(at(WarningLevel::Critical).is_empty());
    assert_eq!(
        at(WarningLevel::Action),
        [format!("{DISPLAY}: Battery almost empty")]
    );
    assert_eq!(at(WarningLevel::None), [format!("close {DISPLAY}")]);
    assert_eq!(at(WarningLevel::Low), [format!("{DISPLAY}: Battery low")]);
}

#[test]
fn charging_closes_the_warning() {
    for state in [
        DeviceState::Charging,
        DeviceState::FullyCharged,
        DeviceState::PendingCharge,
    ] {
        let mut warnings = Warnings::default();
        warnings.update(&laptop(WarningLevel::Low));
        let mut plugged = laptop(WarningLevel::Low);
        plugged.display.as_mut().unwrap().state = state;
        assert_eq!(
            told(warnings.update(&plugged)),
            [format!("close {DISPLAY}")]
        );
        assert!(warnings.update(&plugged).is_empty());
    }
}

#[test]
fn upower_leaving_changes_nothing() {
    let mut warnings = Warnings::default();
    warnings.update(&laptop(WarningLevel::Low));
    assert!(warnings.update(&Devices::default()).is_empty());
    assert!(warnings.update(&laptop(WarningLevel::Low)).is_empty());
}

#[test]
fn a_ups_warns_when_it_discharges_and_nothing_else_does() {
    let mut warnings = Warnings::default();
    let found = devices(
        Some(device(DISPLAY, DeviceKind::Ups, WarningLevel::Discharging)),
        &[
            device("/BAT0", DeviceKind::Battery, WarningLevel::Discharging),
            device("/mouse", DeviceKind::Mouse, WarningLevel::Discharging),
            device("/ups", DeviceKind::Ups, WarningLevel::Discharging),
        ],
    );
    // Once, not once more for the composite
    assert_eq!(
        told(warnings.update(&found)),
        ["/ups: Running on UPS power"]
    );
}

#[test]
fn a_battery_behind_a_ups_is_still_warned_about() {
    let mut warnings = Warnings::default();
    let found = devices(
        Some(device(DISPLAY, DeviceKind::Ups, WarningLevel::None)),
        &[device("/BAT0", DeviceKind::Battery, WarningLevel::Low)],
    );
    assert_eq!(told(warnings.update(&found)), ["/BAT0: Battery low"]);
}

#[test]
fn peripherals_are_warned_about_on_their_own_and_closed_when_gone() {
    let mut warnings = Warnings::default();
    let mut mouse = device("/mouse", DeviceKind::Mouse, WarningLevel::Low);
    mouse.model = "MX Vertical".into();
    let pad = device("/pad", DeviceKind::GamingInput, WarningLevel::Critical);
    let line = device("/AC", DeviceKind::LinePower, WarningLevel::Low);
    // A desktop, with no battery of its own
    let desktop = device(DISPLAY, DeviceKind::Unknown, WarningLevel::None);
    let found = devices(Some(desktop.clone()), &[line, mouse, pad.clone()]);
    assert_eq!(
        told(warnings.update(&found)),
        [
            "/mouse: MX Vertical battery low",
            "/pad: Gaming input battery critically low"
        ]
    );
    let found = devices(Some(desktop), &[pad]);
    assert_eq!(told(warnings.update(&found)), ["close /mouse"]);
}

#[test]
fn the_warning_says_what_is_left_and_what_happens() {
    let warning = |level, action, change: fn(&mut Device)| {
        let mut found = laptop(level);
        found.critical_action = action;
        change(found.display.as_mut().unwrap());
        shown(Warnings::default().update(&found))
    };
    let low = warning(WarningLevel::Low, CriticalAction::PowerOff, |_| {});
    assert_eq!(low.body, "10% remaining.");
    assert_eq!(low.urgency, 1);

    let critical = warning(
        WarningLevel::Critical,
        CriticalAction::PowerOff,
        |battery| {
            battery.time_to_empty = Some(Duration::from_secs(600));
        },
    );
    assert_eq!(
        critical.body,
        "10% remaining, about 10 minutes. The computer will power off when the battery runs out."
    );
    assert_eq!(critical.urgency, 2);

    let action = warning(WarningLevel::Action, CriticalAction::HybridSleep, |_| {});
    assert_eq!(
        action.body,
        "10% remaining. The computer is about to go into hybrid sleep."
    );

    // Nothing is made up about what is not known
    let unknown = warning(WarningLevel::Action, CriticalAction::Unknown, |battery| {
        battery.battery_level = BatteryLevel::Critical;
    });
    assert_eq!(unknown.body, "");
}
