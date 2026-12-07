// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import Quickshell
import Fluid as MD

import qs.Components
import "AppLauncher.js" as AppLauncher

ContextMenu {
    id: contextMenu

    // Desktop entry of the application; null when it has none
    required property DesktopEntry entry
    required property string appName
    required property var toplevels
    required property bool pinned

    signal pinToggled

    anchor.edges: Edges.Top
    anchor.gravity: Edges.Top
    implicitWidth: 220
    contentPadding: 8
    contentSpacing: 2

    Repeater {
        model: contextMenu.toplevels

        delegate: MD.MenuItem {
            required property var modelData

            width: parent.width
            text: modelData?.title || contextMenu.appName
            onTriggered: {
                modelData.minimized = false;
                modelData.activate();
                contextMenu.visible = false;
            }
        }
    }

    MD.MenuDivider {
        width: parent.width
        visible: contextMenu.toplevels.length > 0
    }

    Repeater {
        model: contextMenu.entry?.actions ?? []

        delegate: MD.MenuItem {
            required property DesktopAction modelData

            width: parent.width
            text: modelData?.name ?? ""
            onTriggered: {
                const command = AppLauncher.buildCommand(modelData);
                if (command)
                    Quickshell.execDetached(command);
                contextMenu.visible = false;
            }
        }
    }

    MD.MenuDivider {
        width: parent.width
        visible: (contextMenu.entry?.actions.length ?? 0) > 0
    }

    MD.MenuItem {
        width: parent.width
        text: contextMenu.pinned ? qsTr("Unpin") : qsTr("Pin")
        visible: contextMenu.entry !== null
        onTriggered: {
            contextMenu.pinToggled();
            contextMenu.visible = false;
        }
    }

    MD.MenuItem {
        width: parent.width
        text: qsTr("Restore")
        visible: contextMenu.toplevels.some(t => t.minimized)
        onTriggered: {
            contextMenu.toplevels.filter(t => t.minimized).forEach(t => t.minimized = false);
            contextMenu.visible = false;
        }
    }

    MD.MenuItem {
        width: parent.width
        text: qsTr("Minimize")
        visible: contextMenu.toplevels.some(t => !t.minimized)
        onTriggered: {
            contextMenu.toplevels.forEach(t => t.minimized = true);
            contextMenu.visible = false;
        }
    }

    MD.MenuItem {
        width: parent.width
        text: qsTr("Close")
        visible: contextMenu.toplevels.length > 0
        onTriggered: {
            contextMenu.toplevels.forEach(t => t.close());
            contextMenu.visible = false;
        }
    }
}
