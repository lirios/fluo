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
    // Width of the visible menu
    property real menuWidth: Math.max(MD.Tokens.menu.minimumWidth, content.implicitWidth + contentPadding * 2)

    // Transparent room around the menu, for its shadow to be drawn in
    readonly property real shadowMargin: MD.Tokens.measurement.space200

    // Registered as the open popup whenever the menu is shown
    property var popupCatcher: null

    onVisibleChanged: {
        if (visible && popupCatcher)
            popupCatcher.track(contextMenu);
    }

    grabFocus: true
    color: "transparent"
    implicitWidth: menuWidth + shadowMargin * 2
    implicitHeight: content.implicitHeight + (contentPadding + shadowMargin) * 2

    // Presses around the menu are outside of it
    mask: Region {
        item: card
    }

    MD.ElevationRectangle {
        id: card

        anchors.fill: parent
        anchors.margins: contextMenu.shadowMargin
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
