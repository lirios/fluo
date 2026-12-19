// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import QtQuick.Layouts
import QtQuick.Templates as T
import Fluid as MD

// Toggle of the quick settings. With details, the arrow opens them and the rest
// of the tile toggles. The checked state follows the system, so a click only
// asks for a change.
T.AbstractButton {
    id: control

    property string supportingText
    property string iconName
    property bool hasDetails: false
    readonly property color contentColor: checked ? MD.Style.onPrimaryColor : MD.Style.onSurfaceColor

    signal toggleRequested
    signal detailsRequested

    Layout.fillWidth: true
    implicitWidth: 0
    implicitHeight: 64
    leftPadding: MD.Tokens.measurement.space150
    rightPadding: MD.Tokens.measurement.space50

    hoverEnabled: true
    Accessible.name: text
    Accessible.description: supportingText

    onClicked: toggleRequested()

    background: Rectangle {
        radius: control.checked ? MD.Tokens.measurement.space200 : height / 2
        color: control.checked ? MD.Style.primaryColor : MD.Style.surfaceContainerHighestColor

        Behavior on radius {
            NumberAnimation {
                duration: MD.Tokens.motion.duration.short4
            }
        }

        Rectangle {
            anchors.fill: parent
            radius: parent.radius
            color: control.contentColor
            opacity: control.down ? 0.12 : control.hovered || control.visualFocus ? 0.08 : 0
        }
    }

    contentItem: RowLayout {
        spacing: MD.Tokens.measurement.space100

        MD.Symbol {
            name: control.iconName
            color: control.contentColor
        }

        ColumnLayout {
            Layout.fillWidth: true
            spacing: 0

            MD.Label {
                Layout.fillWidth: true
                typescale: MD.Tokens.typescale.labelLarge
                text: control.text
                color: control.contentColor
                // Labels wrap by default, and the tile has no room for it
                wrapMode: Text.NoWrap
                elide: Text.ElideRight
                Accessible.ignored: true
            }

            MD.Label {
                Layout.fillWidth: true
                typescale: MD.Tokens.typescale.bodySmall
                text: control.supportingText
                textFormat: Text.PlainText
                color: control.contentColor
                // Labels wrap by default, and the tile has no room for it
                wrapMode: Text.NoWrap
                elide: Text.ElideRight
                Accessible.ignored: true
            }
        }

        MD.IconButton {
            type: MD.IconButton.Type.Standard
            size: MD.IconButton.Size.ExtraSmall
            contentColor: control.contentColor
            text: qsTr("%1 details").arg(control.text)
            icon.name: MD.Symbols.chevronRight
            visible: control.hasDetails
            // Narrower than its touch target, to leave room for the labels
            Layout.preferredWidth: MD.Tokens.measurement.space500
            onClicked: control.detailsRequested()
        }
    }
}
