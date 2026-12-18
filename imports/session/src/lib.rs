// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! `Fluo.Session`: the shell's side of the session, for QML, on top of
//! `fluo-session-client`.

// The library is named after the QML plugin, which cxx-qt writes into the qmldir
#![allow(non_snake_case)]

mod session;

fluo_qml_plugin::export_plugin!(fluo_session_qml, "Fluo.Session");
