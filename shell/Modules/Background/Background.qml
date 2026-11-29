// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import Quickshell
import Quickshell.Wayland

Variants {
    model: Quickshell.screens

    PanelWindow {
        id: backgroundWindow

        required property ShellScreen modelData
        readonly property bool darkMode: Application.styleHints.colorScheme === Qt.ColorScheme.Dark

        screen: modelData
        focusable: false
        exclusionMode: ExclusionMode.Ignore
        mask: Region {}
        color: backgroundWindow.darkMode ? "#17152c" : "#dcdaf0"
        WlrLayershell.layer: WlrLayer.Background
        WlrLayershell.namespace: "fluo:background"

        anchors {
            top: true
            bottom: true
            left: true
            right: true
        }

        Image {
            anchors.fill: parent
            asynchronous: true
            fillMode: Image.PreserveAspectCrop
            source: "file://" + Quickshell.shellPath(backgroundWindow.darkMode ? "../wallpapers/fluo-dark.png" : "../wallpapers/fluo-light.png")
        }
    }
}
