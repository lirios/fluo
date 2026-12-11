// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

use cxx_qt_build::{CxxQtBuilder, PluginType, QmlModule};

fn main() {
    // SAFETY: the closure only adds a compiler flag
    unsafe {
        CxxQtBuilder::new_qml_module(
            QmlModule::new("Fluo.Services.AccountsService")
                .version(1, 0)
                .plugin_type(PluginType::Dynamic),
        )
        // The plugin registers the module with the QML engine
        .qt_module("Qml")
        .file("src/accounts.rs")
        // GCC 16 flags a pattern in Qt's own headers, which we can't fix
        .cc_builder(|cc| {
            cc.flag_if_supported("-Wno-sfinae-incomplete");
        })
        .build();
    }
}
