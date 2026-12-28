// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! `Fluo.ScreenLabels`: the names of the screens on them for QML, on top of
//! `fluo-screen-labels`.

// The library is named after the QML plugin, which cxx-qt writes into the qmldir
#![allow(non_snake_case)]

mod screen_labels;

// The plugin needs it, and nothing else here would link it
use cxx_qt_lib as _;

fluo_qml_plugin::export_plugin!(fluo_screen_labels_qml, "Fluo.ScreenLabels");
