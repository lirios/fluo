// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import Quickshell
import Fluid as MD

import qs.Theme
import qs.Components
import "AppLauncher.js" as AppLauncher

ShelfDelegate {
    id: control

    contentItem: MD.Symbol {
        implicitWidth: Theme.shelfIconSize
        implicitHeight: Theme.shelfIconSize

        name: MD.Symbols.apps
        iconWidth: Theme.shelfIconSize
        iconHeight: Theme.shelfIconSize
        color: MD.Style.onPrimaryContainerColor
        Accessible.ignored: true
    }

    onClicked: popup.visible = !popup.visible

    ContextMenu {
        id: popup

        popupCatcher: shelfWindow.popupCatcher
        anchor.item: control
        anchor.edges: Edges.Top | Edges.Left
        anchor.gravity: Edges.Top | Edges.Right
        implicitWidth: 320
        implicitHeight: 420
        contentPadding: 8
        contentSpacing: 0

        ListView {
            width: parent.width
            height: popup.implicitHeight - popup.contentPadding * 2
            clip: true
            boundsBehavior: Flickable.StopAtBounds

            model: ScriptModel {
                values: AppLauncher.listEntries(DesktopEntries.applications.values)
            }

            delegate: MD.MenuItem {
                required property DesktopEntry modelData

                width: ListView.view.width
                text: modelData?.name ?? ""
                icon.source: modelData ? Quickshell.iconPath(modelData.icon, true) : ""
                onTriggered: {
                    const command = AppLauncher.buildCommand(modelData);
                    if (command)
                        Quickshell.execDetached(command);

                    popup.visible = false;
                }
            }
        }
    }
}
