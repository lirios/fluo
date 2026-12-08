// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import QtQuick.Layouts
import QtQuick.Templates as T
import Fluid as MD

// Entry of a detail page, highlighted when it is the one in use
T.ItemDelegate {
    id: control

    property string iconName
    property string supportingText
    property bool current: false
    readonly property color contentColor: current ? MD.Style.primaryColor : MD.Style.onSurfaceColor

    Layout.fillWidth: true
    implicitHeight: 56
    horizontalPadding: MD.Tokens.measurement.space150

    hoverEnabled: true
    Accessible.name: text
    Accessible.description: supportingText

    background: Rectangle {
        radius: MD.Tokens.measurement.space150
        color: control.contentColor
        opacity: control.down ? 0.12 : control.hovered || control.visualFocus ? 0.08 : 0
    }

    contentItem: RowLayout {
        spacing: MD.Tokens.measurement.space150

        MD.Symbol {
            name: control.iconName
            color: control.contentColor
        }

        ColumnLayout {
            Layout.fillWidth: true
            spacing: 0

            MD.Label {
                Layout.fillWidth: true
                typescale: MD.Tokens.typescale.bodyLarge
                text: control.text
                textFormat: Text.PlainText
                color: control.contentColor
                elide: Text.ElideRight
                Accessible.ignored: true
            }

            MD.Label {
                Layout.fillWidth: true
                typescale: MD.Tokens.typescale.bodySmall
                color: MD.Style.onSurfaceVariantColor
                text: control.supportingText
                visible: text !== ""
                Accessible.ignored: true
            }
        }

        MD.Symbol {
            name: MD.Symbols.check
            color: control.contentColor
            visible: control.current
        }
    }
}
