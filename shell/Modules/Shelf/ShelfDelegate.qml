// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import QtQuick.Templates as T
import Fluid as MD

import qs.Theme

T.ToolButton {
    id: control

    signal rightClicked

    implicitWidth: Math.max(implicitBackgroundWidth, implicitContentWidth)
    implicitHeight: Math.max(implicitBackgroundHeight, implicitContentHeight)

    padding: 0
    spacing: 0

    hoverEnabled: true
    focusPolicy: Qt.NoFocus

    background: Rectangle {
        implicitWidth: Theme.shelfIconSize + (Theme.shelfPadding * 2)
        implicitHeight: Theme.shelfIconSize + (Theme.shelfPadding * 2)

        color: control.checked ? MD.Color.transparent(MD.Style.onPrimaryContainerColor, 0.16) : "transparent"

        MD.Ripple {
            anchors.fill: parent

            topLeftRadius: parent.topLeftRadius
            topRightRadius: parent.topRightRadius
            bottomLeftRadius: parent.bottomLeftRadius
            bottomRightRadius: parent.bottomRightRadius

            pressed: control.pressed
            pressX: control.pressX
            pressY: control.pressY

            stateOpacity: control.pressed ? MD.Tokens.iconButton.pressedStateLayerOpacity : MD.Tokens.iconButton.hoverStateLayerOpacity
            color: control.pressed ? MD.Style.onSurfaceVariantColor : "transparent"
        }
    }

    // AbstractButton only accepts the left button, so right clicks are
    // received by a plain child item instead
    MouseArea {
        anchors.fill: parent
        acceptedButtons: Qt.RightButton
        onClicked: control.rightClicked()
    }
}
