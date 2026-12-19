// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! `Fluo.Services.Audio`: the sound devices, application streams and sound
//! cards for QML, on top of `fluo-audio`.

// The library is named after the QML plugin, which cxx-qt writes into the qmldir
#![allow(non_snake_case)]

mod audio;

fluo_qml_plugin::export_plugin!(fluo_audio_qml, "Fluo.Services.Audio");
