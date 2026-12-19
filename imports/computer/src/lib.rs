// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! `Fluo.Services.Computer`: what the device can do, the state of its power
//! supply and batteries, and its power profiles, for QML, on top of
//! `fluo-power`.

// The library is named after the QML plugin, which cxx-qt writes into the qmldir
#![allow(non_snake_case)]

mod computer;

fluo_qml_plugin::export_plugin!(fluo_computer_qml, "Fluo.Services.Computer");
