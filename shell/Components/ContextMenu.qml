// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import Quickshell
import Fluid as MD

PopupWindow {
    id: contextMenu

    default property alias contentData: content.data

    property real contentPadding: MD.Tokens.menu.verticalGroupPadding
    property real contentSpacing: 0

    // Registered as the open popup whenever the menu is shown
    property var popupCatcher: null

    onVisibleChanged: {
        if (visible && popupCatcher)
            popupCatcher.track(contextMenu);
    }

    grabFocus: true
    color: "transparent"
    implicitWidth: Math.max(MD.Tokens.menu.minimumWidth, content.implicitWidth + contentPadding * 2)
    implicitHeight: content.implicitHeight + contentPadding * 2

    MD.ElevationRectangle {
        anchors.fill: parent
        radius: 24
        color: MD.Style.surfaceContainerLowColor
        elevation: MD.Tokens.menu.containerElevation

        Column {
            id: content

            anchors.fill: parent
            anchors.margins: contextMenu.contentPadding
            spacing: contextMenu.contentSpacing
        }
    }
}
