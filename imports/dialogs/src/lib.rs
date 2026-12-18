// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! `Fluo.Dialogs`: the dialogs the portal asks the shell for, for QML, on top
//! of `fluo-dialogs`.

// The library is named after the QML plugin, which cxx-qt writes into the qmldir
#![allow(non_snake_case)]

mod dialogs;

fluo_qml_plugin::export_plugin!(fluo_dialogs_qml, "Fluo.Dialogs");
