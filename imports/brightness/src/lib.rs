// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! `Fluo.Services.Brightness`: backlight devices and their brightness for QML,
//! on top of `fluo-backlight`.

// The library is named after the QML plugin, which cxx-qt writes into the qmldir
#![allow(non_snake_case)]

mod brightness;

fluo_qml_plugin::export_plugin!(fluo_brightness_qml, "Fluo.Services.Brightness");
