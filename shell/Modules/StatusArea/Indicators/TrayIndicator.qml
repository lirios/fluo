// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import Quickshell
import Quickshell.Services.SystemTray
import Quickshell.Widgets

import qs.Theme

Item {
    id: trayItem

    required property SystemTrayItem modelData

    implicitWidth: Theme.statusAreaIconSize
    implicitHeight: Theme.statusAreaIconSize

    IconImage {
        anchors.fill: parent
        implicitSize: Theme.statusAreaIconSize
        source: trayItem.modelData.icon
        asynchronous: true
    }

    QsMenuAnchor {
        id: menuAnchor

        menu: trayItem.modelData.menu
        anchor.item: trayItem
        anchor.edges: Edges.Top
        anchor.gravity: Edges.Top
    }

    MouseArea {
        anchors.fill: parent
        acceptedButtons: Qt.LeftButton | Qt.MiddleButton | Qt.RightButton
        onClicked: mouse => {
            if (mouse.button === Qt.MiddleButton) {
                trayItem.modelData.secondaryActivate();
            } else if (mouse.button === Qt.RightButton || trayItem.modelData.onlyMenu) {
                if (trayItem.modelData.hasMenu)
                    menuAnchor.open();
            } else {
                trayItem.modelData.activate();
            }
        }
    }
}
