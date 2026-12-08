// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import QtQuick.Layouts
import Fluid as MD

// Detail page of the quick settings: a title bar over scrollable content
ColumnLayout {
    id: root

    required property string title
    default property alias contentData: content.data

    signal back

    spacing: MD.Tokens.measurement.space100

    RowLayout {
        Layout.fillWidth: true

        MD.IconButton {
            type: MD.IconButton.Type.Standard
            text: qsTr("Back")
            icon.name: MD.Symbols.arrowBack
            onClicked: root.back()
        }

        MD.Label {
            Layout.fillWidth: true
            typescale: MD.Tokens.typescale.titleMedium
            text: root.title
        }
    }

    Flickable {
        Layout.fillWidth: true
        Layout.fillHeight: true
        clip: true
        contentWidth: width
        contentHeight: content.implicitHeight
        boundsBehavior: Flickable.StopAtBounds

        ColumnLayout {
            id: content

            width: parent.width
            spacing: 0
        }
    }
}
