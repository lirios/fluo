// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

use cxx_qt_build::{CxxQtBuilder, PluginType, QmlModule};

fn main() {
    CxxQtBuilder::new_qml_module(
        QmlModule::new("Fluo.Services.AccountsService")
            .version(1, 0)
            .plugin_type(PluginType::Dynamic),
    )
    // The plugin registers the module with the QML engine
    .qt_module("Qml")
    .file("src/accounts.rs")
    .build();
}
