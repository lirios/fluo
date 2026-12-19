// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import QtQuick.Layouts
import Fluid as MD

// The surface of the on-screen display: a large icon over either a progress
// bar or a line of text
MD.ElevationRectangle {
    id: card

    property string iconName
    property string text
    property bool progressVisible: false
    // From 0 to 1
    property real value: 0

    implicitWidth: 256
    implicitHeight: 256

    color: MD.Style.surfaceContainerHighColor
    radius: 28
    elevation: MD.Tokens.elevation.level3

    ColumnLayout {
        anchors.fill: parent
        anchors.margins: MD.Tokens.measurement.space300
        spacing: MD.Tokens.measurement.space200

        MD.Symbol {
            Layout.fillWidth: true
            Layout.fillHeight: true

            name: card.iconName
            iconWidth: 128
            iconHeight: 128
            color: MD.Style.onSurfaceColor
        }

        OsdProgressBar {
            Layout.fillWidth: true

            visible: card.progressVisible
            value: card.value
        }

        MD.Label {
            Layout.fillWidth: true

            visible: !card.progressVisible && text !== ""
            text: card.text
            typescale: MD.Tokens.typescale.titleMedium
            horizontalAlignment: Text.AlignHCenter
            elide: Text.ElideRight
        }
    }
}
