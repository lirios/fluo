// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! Following devices and power profiles of mocks on a private bus.

#[path = "../../logind/tests/common/mod.rs"]
mod bus;
mod common;

use std::{
    sync::{Mutex, mpsc},
    time::Duration,
};

use bus::Bus;
use common::{Device, MockProfiles, MockUPower, device_path};
use fluo_power::{
    CriticalAction, DeviceKind, Event, PowerProfiles, Service, WarningLevel, watch_devices,
};
use futures_util::{Stream, StreamExt};

async fn next<T>(stream: &mut (impl Stream<Item = T> + Unpin)) -> T {
    tokio::time::timeout(Duration::from_secs(10), stream.next())
        .await
        .expect("something new")
        .expect("the stream goes on")
}

#[tokio::test]
async fn devices_are_followed_as_they_come_change_and_go() {
    let dir = tempfile::tempdir().unwrap();
    let Some(bus) = Bus::start(dir.path()) else {
        eprintln!("Skipped: dbus-daemon is not installed");
        return;
    };
    let client = bus.connect().await;
    let mut devices = watch_devices(&client).await.unwrap();

    // Nothing comes while UPower is not there
    assert!(
        tokio::time::timeout(Duration::from_millis(200), devices.next())
            .await
            .is_err()
    );

    let upower = MockUPower::start(
        bus.connect().await,
        "HybridSleep",
        &[
            ("DisplayDevice", Device::battery()),
            ("battery_BAT0", Device::battery()),
        ],
    )
    .await;
    let found = next(&mut devices).await;
    assert!(found.available);
    assert_eq!(found.critical_action, CriticalAction::HybridSleep);
    assert_eq!(found.display.as_ref().unwrap().kind, DeviceKind::Battery);
    assert_eq!(found.devices.len(), 1);
    assert_eq!(found.devices[0].path, device_path("battery_BAT0"));

    upower.add("mouse", Device::mouse()).await;
    let found = next(&mut devices).await;
    let kinds: Vec<_> = found.batteries().map(|device| device.kind).collect();
    assert_eq!(kinds, [DeviceKind::Battery, DeviceKind::Mouse]);

    upower
        .change("mouse", |mouse| {
            mouse.warning = 3;
            mouse.percentage = 9.0;
        })
        .await;
    let found = next(&mut devices).await;
    assert_eq!(found.devices[1].warning, WarningLevel::Low);
    assert_eq!(found.devices[1].percentage(), Some(9.0));
    assert_eq!(found.devices[1].model, "MX Mouse");

    upower
        .change("DisplayDevice", |battery| battery.warning = 4)
        .await;
    let found = next(&mut devices).await;
    assert_eq!(found.display.unwrap().warning, WarningLevel::Critical);

    upower.remove("mouse").await;
    assert_eq!(next(&mut devices).await.devices.len(), 1);

    // A daemon that goes away is forgotten
    upower.stop().await;
    let found = next(&mut devices).await;
    assert!(!found.available && found.devices.is_empty() && found.display.is_none());
}

// The mocks answer from zbus's own thread, so this one may block on the events
#[tokio::test]
async fn the_service_reports_batteries_and_chooses_power_profiles() {
    let dir = tempfile::tempdir().unwrap();
    let Some(bus) = Bus::start(dir.path()) else {
        eprintln!("Skipped: dbus-daemon is not installed");
        return;
    };
    let _upower = MockUPower::start(
        bus.connect().await,
        "PowerOff",
        &[("mouse", Device::mouse())],
    )
    .await;

    let (sender, events) = mpsc::channel();
    let sender = Mutex::new(sender);
    let service = Service::start_on(bus.connect().await, move |event| {
        sender.lock().unwrap().send(event).is_ok()
    });
    // Waits for the next event that `wanted` picks, as the daemons answer in
    // any order
    let wait = |wanted: fn(&Event) -> bool| loop {
        let event = events
            .recv_timeout(Duration::from_secs(10))
            .expect("an event");
        if wanted(&event) {
            break event;
        }
    };
    let batteries = |event: &Event| matches!(event, Event::Batteries(_));
    let profiles = |event: &Event| matches!(event, Event::PowerProfiles(_));
    let failed = |event: &Event| matches!(event, Event::ProfileFailed { .. });
    let Event::Batteries(found) = wait(batteries) else {
        unreachable!();
    };
    assert_eq!(found.len(), 1);

    // Without the service, a choice fails
    assert!(service.set_power_profile("power-saver"));
    let Event::ProfileFailed { name, .. } = wait(failed) else {
        unreachable!();
    };
    assert_eq!(name, "org.freedesktop.DBus.Error.ServiceUnknown");

    let mock = MockProfiles::start(bus.connect().await).await;
    let offered = PowerProfiles {
        available: true,
        active: "balanced".into(),
        profiles: vec![
            "power-saver".into(),
            "balanced".into(),
            "performance".into(),
        ],
        degraded: String::new(),
    };
    assert_eq!(wait(profiles), Event::PowerProfiles(offered.clone()));

    assert!(service.set_power_profile("power-saver"));
    let saving = PowerProfiles {
        active: "power-saver".into(),
        ..offered
    };
    assert_eq!(wait(profiles), Event::PowerProfiles(saving.clone()));

    mock.degrade("lap-detected").await;
    assert_eq!(
        wait(profiles),
        Event::PowerProfiles(PowerProfiles {
            degraded: "lap-detected".into(),
            ..saving
        })
    );

    // A refusal comes back
    assert!(service.set_power_profile("performance"));
    let Event::ProfileFailed { message, .. } = wait(failed) else {
        unreachable!();
    };
    assert!(message.contains("Not allowed"), "{message}");
    assert_eq!(*mock.asked.lock().unwrap(), ["power-saver", "performance"]);

    mock.stop().await;
    assert_eq!(
        wait(profiles),
        Event::PowerProfiles(PowerProfiles::default())
    );
}
