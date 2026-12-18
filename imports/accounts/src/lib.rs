// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! `Fluo.Services.AccountsService`: the user accounts of the system for QML, on
//! top of `fluo-accounts`.

// The library is named after the QML plugin, which cxx-qt writes into the qmldir
#![allow(non_snake_case)]

mod accounts;

fluo_qml_plugin::export_plugin!(fluo_accounts_qml, "Fluo.Services.AccountsService");
