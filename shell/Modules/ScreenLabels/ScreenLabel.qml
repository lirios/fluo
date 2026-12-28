// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import Fluid as MD

// The connector of a screen over the name of the monitor, which is called as in
// the Displays settings
MD.ElevationRectangle {
    id: label

    property string connector
    property string modelName

    readonly property bool builtIn: /^(eDP|LVDS|DSI)/.test(connector)
    // The compositor says Unknown when the monitor does not say
    readonly property bool named: modelName !== "" && modelName !== "Unknown"

    implicitWidth: Math.ceil(Math.max(connectorLabel.implicitWidth, nameLabel.implicitWidth)) + MD.Tokens.measurement.space300 * 2
    implicitHeight: column.implicitHeight + MD.Tokens.measurement.space200 * 2

    color: MD.Style.primaryContainerColor
    radius: MD.Tokens.shape.cornerValueLarge
    elevation: MD.Tokens.elevation.level3

    Column {
        id: column

        anchors.centerIn: parent
        width: parent.width - MD.Tokens.measurement.space300 * 2

        MD.Label {
            id: connectorLabel

            width: parent.width
            text: label.connector
            textFormat: Text.PlainText
            typescale: MD.Tokens.typescale.displaySmall
            color: MD.Style.onPrimaryContainerColor
            wrapMode: Text.NoWrap
            elide: Text.ElideRight
        }

        MD.Label {
            id: nameLabel

            width: parent.width
            text: label.builtIn ? qsTr("Built-in display") : label.named ? label.modelName : qsTr("Display")
            textFormat: Text.PlainText
            typescale: MD.Tokens.typescale.titleMedium
            color: MD.Style.onPrimaryContainerColor
            wrapMode: Text.NoWrap
            elide: Text.ElideRight
        }
    }
}
