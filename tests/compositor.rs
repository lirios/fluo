// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! What QML sees of `Fluo.Compositor`, the link to the compositor. The link
//! itself is tested in `fluo-shell-client`, against a compositor of its own.

mod common;

use fluo_qml_tests::Qml;

fn main() {
    let Some(setup) = common::setup() else {
        return;
    };
    // Without a socket from the compositor, there is no link
    // Safety: there is no other thread yet
    unsafe { std::env::remove_var("FLUO_SHELL_SOCKET") };

    let mut qml = Qml::load(
        &setup.modules,
        "Fluo.Compositor",
        "    readonly property var compositor: Compositor\n",
    );
    assert_eq!(qml.eval("compositor.available"), "false");
    assert_eq!(qml.eval("compositor.activeOutput"), "");
}
