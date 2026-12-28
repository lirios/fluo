// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! What QML sees of `Fluo.ScreenLabels`, both as the shell and as a program that
//! asks it. The two sides are tested in `fluo-screen-labels`.

mod common;

use fluo_qml_tests::Qml;

const SHELL: &str = "    readonly property var labels: ScreenLabels\n";

const PROGRAM: &str = r#"
    property var request: null
    readonly property Component component: Component {
        ScreenLabelsRequest {}
    }
"#;

fn main() {
    let Some(setup) = common::setup() else {
        return;
    };
    let mut shell = Qml::load(&setup.modules, "Fluo.ScreenLabels", SHELL);
    assert_eq!(shell.eval("labels.wanted"), "false");

    let mut program = shell.load_another(&setup.modules, "Fluo.ScreenLabels", PROGRAM);
    program.eval("request = component.createObject(root)");
    assert_eq!(program.eval("request.active"), "false");
    program.eval("request.active = true");
    assert_eq!(program.eval("request.active"), "true");
    shell.wait_for("labels.wanted", "true");
    program.eval("request.active = false");
    shell.wait_for("labels.wanted", "false");

    // As when the page is closed. The event loop of the test does not serve
    // `destroy()`, so everything goes.
    program.eval("request.active = true");
    shell.wait_for("labels.wanted", "true");
    drop(program);
    shell.wait_for("labels.wanted", "false");
}
