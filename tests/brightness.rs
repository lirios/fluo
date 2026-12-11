// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! What QML sees of `Fluo.Services.Brightness`: how it is registered and what it
//! exposes. The logic behind it is tested in `fluo-backlight`. It runs on any
//! machine, with or without a backlight.

mod common;

use fluo_qml_tests::Qml;

const MEMBERS: &str = r#"
    readonly property var brightness: Brightness

    // How often each signal was emitted
    property int brightnessChanges: 0
    property int deviceChanges: 0
    property int availableChanges: 0

    readonly property Connections connections: Connections {
        target: root.brightness

        function onBrightnessChanged() { root.brightnessChanges++; }
        function onDeviceChanged() { root.deviceChanges++; }
        function onAvailableChanged() { root.availableChanges++; }
    }
"#;

fn main() {
    let Some(setup) = common::setup() else {
        return;
    };
    // The module writes through the system bus, which the private one stands in for
    let mut qml = Qml::load(&setup.modules, "Fluo.Services.Brightness", MEMBERS);

    // It exposes the properties
    assert_eq!(
        qml.eval(
            "['devices', 'device', 'available', 'maximum', 'value']
                 .filter(name => brightness[name] === undefined).join()"
        ),
        ""
    );
    assert_eq!(
        qml.eval("brightness.available === (brightness.maximum > 0)"),
        "true"
    );
    assert_eq!(
        qml.eval("brightness.value >= 0 && brightness.value <= 1"),
        "true"
    );
    // Without a backlight, there is nothing to control
    assert_eq!(
        qml.eval("brightness.devices.length > 0 || !brightness.available"),
        "true"
    );

    // Unknown devices have no range
    assert_eq!(qml.eval("brightness.brightness('no-such-device')"), "0");
    assert_eq!(
        qml.eval("brightness.maximumBrightness('no-such-device')"),
        "0"
    );
    // There is nothing to write, so nothing is announced
    qml.eval("brightness.setBrightness('no-such-device', 0.5)");
    assert_eq!(qml.eval("brightnessChanges"), "0");

    // Selecting a device that does not exist
    let original = qml.eval("brightness.device");
    let was_available = qml.eval("brightness.available") == "true";
    qml.eval("deviceChanges = availableChanges = 0");

    qml.eval("brightness.device = 'no-such-device'");
    assert_eq!(qml.eval("deviceChanges"), "1");
    assert_eq!(qml.eval("brightness.device"), "no-such-device");
    assert_eq!(qml.eval("brightness.available"), "false");
    assert_eq!(qml.eval("brightness.maximum"), "0");
    assert_eq!(qml.eval("brightness.value"), "0");
    assert_eq!(
        qml.eval("availableChanges"),
        if was_available { "1" } else { "0" }
    );

    // Reading the system again falls back to a device that exists
    qml.eval("brightness.refresh()");
    assert_eq!(qml.eval("brightness.device"), original);
    assert_eq!(qml.eval("deviceChanges"), "2");
}
