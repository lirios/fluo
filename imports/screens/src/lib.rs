// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! `Fluo.Services.Screens`: the screens and how they are set up for QML, on top
//! of `fluo-screens`.

// The library is named after the QML plugin, which cxx-qt writes into the qmldir
#![allow(non_snake_case)]

mod screens;

fluo_qml_plugin::export_plugin!(fluo_screens_qml, "Fluo.Services.Screens");
