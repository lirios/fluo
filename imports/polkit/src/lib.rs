// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! `Fluo.Services.Polkit`: polkit's authorizations for QML, on top of
//! `fluo-polkit`.

// The library is named after the QML plugin, which cxx-qt writes into the qmldir
#![allow(non_snake_case)]

mod authorized_action;

fluo_qml_plugin::export_plugin!(fluo_polkit_qml, "Fluo.Services.Polkit");
