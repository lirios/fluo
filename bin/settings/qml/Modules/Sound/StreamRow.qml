// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Controls.impl
import Fluid as MD
import io.liri.Fluo.Settings

// What an application plays or records
VolumeRow {
    id: row

    required property string name
    required property string description
    required property string iconName
    required hasVolume

    text: name || qsTr("Unknown application")
    supportingText: description
    picture: Item {
        // An icon of the theme, or else a file
        readonly property bool isFile: row.iconName.startsWith("/")

        implicitWidth: 32
        implicitHeight: 32

        // Fluid's icons are only the Material symbols
        IconImage {
            id: image

            anchors.fill: parent
            name: parent.isFile ? "" : row.iconName
            source: parent.isFile ? "file://" + row.iconName : ""
            sourceSize: Qt.size(32, 32)
        }

        MD.Symbol {
            anchors.centerIn: parent
            visible: image.status !== Image.Ready
            name: MD.Symbols.apps
            color: MD.Style.onSurfaceVariantColor
        }
    }
}
