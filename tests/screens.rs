// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! What QML sees of `Fluo.Services.Screens`, against a compositor of its own.
//! The logic behind it is tested in `fluo-screens`.

mod common;
#[path = "../crates/screens/tests/common/mod.rs"]
mod compositor;

use compositor::{Answer, Compositor, laptop_and_monitor};
use fluo_qml_tests::Qml;

// A delegate for each row, as a view has, counting how many were made
const MEMBERS: &str = r#"
    readonly property var screens: Screens
    property int created: 0
    property int failures: 0

    readonly property Connections connections: Connections {
        target: Screens
        function onApplyFailed() {
            root.failures++;
        }
    }
    readonly property Instantiator rows: Instantiator {
        model: Screens.screens
        delegate: QtObject {
            required property string name
            required property string make
            required property string modelName
            required property bool builtIn
            required property bool shown
            required property bool lastOn
            required property int desktopX
            required property int desktopY
            required property int desktopWidth
            required property int desktopHeight
            required property var resolution
            required property var resolutions
            required property int refreshRate
            required property var refreshRates
            required property real scaleFactor
            required property var scaleFactors
            required property int orientation

            Component.onCompleted: root.created++
        }
    }

    function screen(name) {
        return Array.from({ length: rows.count }, (_, i) => rows.objectAt(i))
            .find(row => row.name === name) ?? null;
    }

    function place(name) {
        const row = screen(name);
        return [row.desktopX, row.desktopY, row.desktopWidth, row.desktopHeight].join();
    }
"#;

fn main() {
    let Some(setup) = common::setup() else {
        return;
    };
    let socket = setup.dir.path().join("wayland");
    let compositor = Compositor::start(&socket, laptop_and_monitor());
    // Safety: the thread of the compositor does not read the environment
    unsafe {
        std::env::remove_var("WAYLAND_SOCKET");
        std::env::set_var("WAYLAND_DISPLAY", &socket);
    }

    let mut qml = Qml::load(&setup.modules, "Fluo.Services.Screens", MEMBERS);
    qml.wait_for("screens.available", "true");
    assert_eq!(qml.eval("screens.screens.count"), "2");
    assert_eq!(qml.eval("screens.shownCount"), "2");
    assert_eq!(qml.eval("screens.changed"), "false");
    assert_eq!(qml.eval("screens.names.join()"), "eDP-1,DP-1");
    assert_eq!(qml.eval("screen('eDP-1').builtIn"), "true");
    assert_eq!(
        qml.eval("const desk = screen('DP-1'); [desk.make, desk.modelName, desk.builtIn].join()"),
        "Liri,Desk monitor,false"
    );
    assert_eq!(qml.eval("place('DP-1')"), "1920,0,2560,1440");
    assert_eq!(
        qml.eval(
            "const desk = screen('DP-1');
             [desk.resolution.width, desk.resolutions.length, desk.resolutions[1].height,
              desk.refreshRate, desk.refreshRates.length, desk.scaleFactors[1]].join()"
        ),
        "2560,2,1080,59951,1,1.25"
    );

    // What is set only shows here, and the rows change in place
    qml.eval(
        "screens.setScale('eDP-1', 1.5);
         screens.setTransform('DP-1', 1);
         screens.moveTo('DP-1', -4000.4, 0)",
    );
    assert_eq!(qml.eval("place('DP-1')"), "0,0,1440,2560");
    assert_eq!(qml.eval("place('eDP-1').split(',')[0]"), "1440");
    assert_eq!(qml.eval("screens.desktop.width"), "2720");
    assert_eq!(qml.eval("screens.changed"), "true");
    assert_eq!(qml.eval("created"), "2");
    assert_eq!(compositor.asked(), 0);
    qml.eval("screens.reset(); screens.placeBeside('DP-1', Screens.Left)");
    assert_eq!(qml.eval("place('eDP-1')"), "2560,0,1920,1200");
    qml.eval("screens.setEnabled('DP-1', false)");
    assert_eq!(qml.eval("screen('eDP-1').lastOn"), "true");
    assert_eq!(qml.eval("screens.shownCount"), "1");
    qml.eval("screens.reset()");
    assert_eq!(qml.eval("screens.changed"), "false");

    // It is applied, and goes back
    qml.eval("screens.setResolution('DP-1', 1920, 1080); screens.apply()");
    assert_eq!(qml.eval("screens.busy"), "true");
    qml.wait_for("screens.confirming", "true");
    assert_eq!(qml.eval("screens.busy"), "false");
    assert_eq!(qml.eval("screens.changed"), "false");
    assert_eq!(qml.eval("screens.secondsLeft > 10"), "true");
    assert_eq!(compositor.screen("DP-1").mode, (1920, 1080, 60_000));
    qml.eval("screens.revert()");
    qml.wait_for("screens.confirming", "false");
    qml.wait_for("screen('DP-1').resolution.width", "2560");
    assert_eq!(compositor.screens(), laptop_and_monitor());

    // It is applied, and stays
    qml.eval("screens.setScale('eDP-1', 2); screens.apply()");
    qml.wait_for("screens.confirming", "true");
    qml.eval("screens.keep()");
    qml.wait_for("screens.confirming", "false");
    assert_eq!(compositor.screen("eDP-1").scale, 2.0);
    assert_eq!(qml.eval("created"), "2");

    // What does not work can be changed and tried again
    compositor.answer(&[Answer::Fail]);
    qml.eval("screens.setScale('eDP-1', 1); screens.apply()");
    qml.wait_for("failures", "1");
    assert_eq!(
        qml.eval("[screens.busy, screens.changed].join()"),
        "false,true"
    );

    // It follows the screens that come and go
    let monitor = compositor.unplug("DP-1");
    qml.wait_for("screens.screens.count", "1");
    assert_eq!(qml.eval("screens.changed"), "false");
    compositor.plug(monitor);
    qml.wait_for("screens.screens.count", "2");

    // Without a compositor, there is nothing to set up
    drop(compositor);
    qml.wait_for("screens.available", "false");
}
