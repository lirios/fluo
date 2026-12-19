// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! What QML sees of `Fluo.Services.Computer`, against a mock logind and UPower
//! on a private bus that stands in for the system bus.

mod common;
#[path = "../crates/power/tests/common/mod.rs"]
mod upower;

use std::sync::{Arc, Mutex};

use fluo_qml_tests::Qml;
use upower::{Device, MockProfiles, MockUPower};
use zbus::{fdo, interface};

#[derive(Clone, Default)]
struct Logind {
    calls: Arc<Mutex<Vec<&'static str>>>,
}

#[interface(name = "org.freedesktop.login1.Manager")]
impl Logind {
    fn can_power_off(&self) -> String {
        "yes".into()
    }

    fn can_reboot(&self) -> String {
        "yes".into()
    }

    fn can_suspend(&self) -> String {
        "challenge".into()
    }

    fn can_hibernate(&self) -> String {
        "na".into()
    }

    fn can_hybrid_sleep(&self) -> String {
        "no".into()
    }

    fn suspend(&self, _interactive: bool) {
        self.calls.lock().unwrap().push("Suspend");
    }

    fn reboot(&self, _interactive: bool) -> fdo::Result<()> {
        Err(fdo::Error::AccessDenied("Not allowed".into()))
    }
}

const MEMBERS: &str = r#"
    readonly property var computer: Computer
    property var failures: []

    readonly property Connections connections: Connections {
        target: root.computer

        function onRequestFailed(action, errorName, errorMessage) {
            root.failures = root.failures.concat(`${action} ${errorName}`);
        }
    }
"#;

fn main() {
    let Some(setup) = common::setup() else {
        return;
    };

    // The mocks answer from these threads while this one runs Qt
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();
    let logind = Logind::default();
    let _daemons = runtime.block_on(async {
        let daemons = setup.bus.connect().await;
        let server = daemons.object_server();
        server
            .at("/org/freedesktop/login1", logind.clone())
            .await
            .unwrap();
        daemons
            .request_name("org.freedesktop.login1")
            .await
            .unwrap();
        daemons
    });
    // A mouse that only tells roughly how charged it is
    let mouse = Device {
        battery_level: 8,
        ..Device::mouse()
    };
    let upower = runtime.block_on(async {
        MockUPower::start(
            setup.bus.connect().await,
            "PowerOff",
            &[("battery_BAT0", Device::battery()), ("mouse", mouse)],
        )
        .await
    });
    let profiles = runtime.block_on(async { MockProfiles::start(setup.bus.connect().await).await });

    let mut qml = Qml::load(&setup.modules, "Fluo.Services.Computer", MEMBERS);
    qml.wait_for("computer.login1Available", "true");
    qml.wait_for("computer.upowerAvailable", "true");

    // It reads the capabilities
    qml.wait_for("computer.canPowerOff", "true");
    qml.wait_for("computer.canReboot", "true");
    // A challenge means the user can authenticate
    qml.wait_for("computer.canSuspend", "true");
    qml.wait_for("computer.canHibernate", "false");
    qml.wait_for("computer.canHybridSleep", "false");

    // It reads the power state
    qml.wait_for("computer.powerSource", "1");
    qml.wait_for("computer.lidPresent", "false");
    qml.wait_for("computer.lidClosed", "false");

    // It lists the batteries
    qml.wait_for(
        "computer.batteries.map(b => `${b.kind}:${b.name}:${b.percentage}:${b.level}:${b.state}`).join()",
        "battery:Internal:80::discharging,mouse:MX Mouse:-1:full:discharging",
    );
    runtime.block_on(upower.remove("mouse"));
    qml.wait_for("computer.batteries.length", "1");

    // It follows the power profiles, and chooses one
    qml.wait_for("computer.powerProfilesAvailable", "true");
    qml.wait_for(
        "computer.powerProfiles.join()",
        "power-saver,balanced,performance",
    );
    qml.wait_for("computer.powerProfile", "balanced");
    qml.eval("computer.powerProfile = 'power-saver'");
    qml.wait_for("computer.powerProfile", "power-saver");
    runtime.block_on(profiles.degrade("lap-detected"));
    qml.wait_for("computer.performanceDegraded", "lap-detected");
    qml.eval("computer.powerProfile = 'performance'");
    qml.wait_for(
        "failures.join()",
        "SetPowerProfile org.freedesktop.DBus.Error.AccessDenied",
    );
    qml.eval("failures = []");
    runtime.block_on(profiles.stop());
    qml.wait_for("computer.powerProfilesAvailable", "false");

    // It performs actions
    qml.eval("computer.suspend()");
    qml.wait_until("the suspend", || {
        *logind.calls.lock().unwrap() == ["Suspend"]
    });

    // It reports errors
    qml.eval("computer.reboot()");
    qml.wait_for(
        "failures.join()",
        "Reboot org.freedesktop.DBus.Error.AccessDenied",
    );
}
