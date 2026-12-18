// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import QtQuick.Templates as T
import Fluid as MD

import qs.Theme

// Rounded button of the status area, highlighted while its popup is open
T.AbstractButton {
    id: control

    property bool open: false
    readonly property color contentColor: open ? MD.Style.onPrimaryColor : MD.Style.onSurfaceColor

    implicitWidth: Math.max(implicitHeight, implicitContentWidth + leftPadding + rightPadding)
    implicitHeight: Theme.statusPillHeight
    horizontalPadding: MD.Tokens.measurement.space150

    hoverEnabled: true
    focusPolicy: Qt.NoFocus

    background: Rectangle {
        radius: height / 2
        color: control.open ? MD.Style.primaryColor : MD.Style.surfaceContainerHighColor

        Rectangle {
            anchors.fill: parent
            radius: parent.radius
            color: control.contentColor
            opacity: control.down ? 0.12 : control.hovered || control.visualFocus ? 0.08 : 0
        }
    }
}
