// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Layouts
import Fluid as MD

// The applications that hold something back, each with its reason
ColumnLayout {
    id: list

    // What they hold back
    required property string title
    // As {who, why}, with the application ID or name as who
    required property var blockers

    Layout.fillWidth: true
    spacing: MD.Tokens.measurement.space50
    visible: blockers.length > 0

    MD.Label {
        Layout.fillWidth: true
        typescale: MD.Tokens.typescale.labelLarge
        text: list.title
        wrapMode: MD.Label.Wrap
    }

    Repeater {
        // More would push the actions off the screen
        model: list.blockers.slice(0, 5)

        MD.Label {
            required property var modelData

            Layout.fillWidth: true
            typescale: MD.Tokens.typescale.bodyMedium
            color: MD.Style.onSurfaceVariantColor
            text: qsTr("%1: %2").arg(PowerState.nameOf(modelData.who)).arg(modelData.why)
            textFormat: Text.PlainText
            elide: Text.ElideRight
        }
    }

    MD.Label {
        typescale: MD.Tokens.typescale.bodyMedium
        color: MD.Style.onSurfaceVariantColor
        text: qsTr("and %n more", "", list.blockers.length - 5)
        visible: list.blockers.length > 5
    }
}
