// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! `Fluo.Compositor`: the shell's link to the compositor, for QML, on top of
//! `fluo-shell-client`.

// The library is named after the QML plugin, which cxx-qt writes into the qmldir
#![allow(non_snake_case)]

mod compositor;

fluo_qml_plugin::export_plugin!(fluo_compositor_qml, "Fluo.Compositor");
