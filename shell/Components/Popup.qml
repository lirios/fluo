// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import Quickshell
import Fluid as MD

PopupWindow {
    id: popupWindow

    default property alias contentData: content.data

    // Registered as the open popup whenever the menu is shown
    property var popupCatcher: null

    // Transparent room around the card, for its shadow to be drawn in
    readonly property real shadowMargin: MD.Tokens.measurement.space200

    onVisibleChanged: {
        if (visible && popupCatcher)
            popupCatcher.track(popupWindow);
    }

    color: "transparent"

    grabFocus: true

    // The content decides how big the popup is
    implicitWidth: content.width + (MD.Tokens.measurement.space300 + shadowMargin) * 2
    implicitHeight: content.height + (MD.Tokens.measurement.space300 + shadowMargin) * 2

    // Presses around the card are outside of the popup
    mask: Region {
        item: card
    }

    MD.ElevationRectangle {
        id: card

        anchors.fill: parent
        anchors.margins: popupWindow.shadowMargin
        topLeftRadius: MD.Tokens.dialog.containerShape.topLeft
        topRightRadius: MD.Tokens.dialog.containerShape.topRight
        bottomLeftRadius: MD.Tokens.dialog.containerShape.bottomLeft
        bottomRightRadius: MD.Tokens.dialog.containerShape.bottomRight
        color: MD.Style.surfaceContainerHighColor
        elevation: MD.Tokens.dialog.containerElevation

        Accessible.role: Accessible.Dialog
        Accessible.ignored: false

        // Sized by what it holds: children must not anchor to or size
        // themselves after their parent
        Item {
            id: content

            anchors.centerIn: parent
            width: childrenRect.width
            height: childrenRect.height
        }
    }
}
