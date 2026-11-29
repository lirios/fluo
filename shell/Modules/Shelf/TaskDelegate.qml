// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import QtQuick.Templates as T
import Quickshell
import Quickshell.Wayland
import Quickshell.Widgets
import Fluid as MD

import qs.Components
import qs.Settings
import qs.Theme
import "AppLauncher.js" as AppLauncher
import "TaskTracker.js" as TaskTracker

ShelfDelegate {
    id: delegate

    // Application key, see TaskTracker.applicationKey()
    required property string modelData

    readonly property var toplevels: TaskTracker.toplevelsOf(modelData, ToplevelManager.toplevels.values, DesktopEntries.applications.values, name => DesktopEntries.heuristicLookup(name))
    // Desktop entry of the application; null when it has none
    readonly property DesktopEntry entry: TaskTracker.entryOfApplication(modelData, toplevels, DesktopEntries.applications.values, name => DesktopEntries.heuristicLookup(name))
    readonly property bool running: toplevels.length > 0
    readonly property bool active: toplevels.some(t => t.activated)
    readonly property bool pinned: !!entry && ShelfSettings.pinnedApps.includes(entry.id)
    readonly property string appId: toplevels[0]?.appId ?? modelData
    readonly property string appName: entry?.name ?? appId
    readonly property string iconSource: Quickshell.iconPath(entry ? entry.icon : appId, true) || Quickshell.iconPath("application-x-executable", true)

    // Set when the shelf launches the application, until its first window
    // appears or the launch times out
    property bool starting: false

    // Set by a press, to keep the tooltip hidden until the pointer leaves
    property bool toolTipDismissed: false

    checked: active

    onRunningChanged: {
        if (running)
            starting = false;
    }

    onHoveredChanged: {
        if (!hovered)
            toolTipDismissed = false;
    }

    onPressed: toolTipDismissed = true

    onClicked: {
        shelfWindow.popupCatcher.close();

        if (delegate.running) {
            const toplevel = delegate.toplevels[0];
            toplevel.minimized = false;
            toplevel.activate();
        } else {
            const command = AppLauncher.buildCommand(delegate.entry);
            if (command) {
                Quickshell.execDetached(command);
                delegate.starting = true;
            }
        }
    }

    onRightClicked: {
        toolTipDismissed = true;
        contextMenu.visible = true;
    }

    Timer {
        interval: 10000
        running: delegate.starting
        onTriggered: delegate.starting = false
    }

    // Vertical offset of the icon, animated while the application starts
    property real bounceOffset: 0

    // Bounce animation for starting state. It runs to the end of the cycle so
    // that the icon always comes back to rest.
    SequentialAnimation on bounceOffset {
        loops: Animation.Infinite
        running: delegate.starting
        alwaysRunToEnd: true

        NumberAnimation {
            from: 0
            to: -Theme.shelfBounceHeight
            easing.type: Easing.OutExpo
            duration: 300
        }

        NumberAnimation {
            from: -Theme.shelfBounceHeight
            to: 0
            easing.type: Easing.OutBounce
            duration: 1000
        }

        PauseAnimation {
            duration: 500
        }
    }

    contentItem: Item {
        implicitWidth: Theme.shelfIconSize
        implicitHeight: Theme.shelfIconSize

        IconImage {
            anchors.centerIn: parent
            anchors.verticalCenterOffset: delegate.bounceOffset
            implicitSize: Theme.shelfIconSize
            source: delegate.iconSource
            visible: delegate.iconSource !== ""
            asynchronous: true
        }

        // Running indicator; change color when the app has focus
        Rectangle {
            anchors.horizontalCenter: parent.horizontalCenter
            anchors.bottom: parent.bottom
            anchors.bottomMargin: 1
            width: parent.width / 2
            height: 4
            radius: 2
            color: delegate.active ? MD.Style.onSurfaceColor : MD.Style.onSurfaceVariantColor
            opacity: delegate.running ? 1 : 0

            Behavior on opacity {
                NumberAnimation {
                    duration: MD.Tokens.motion.duration.medium1
                }
            }

            Behavior on color {
                ColorAnimation {
                    duration: MD.Tokens.motion.duration.medium1
                }
            }
        }
    }

    ToolTip {
        anchor.item: delegate
        text: delegate.appName
        active: delegate.hovered && !delegate.toolTipDismissed && !contextMenu.visible
    }

    ShelfContextMenu {
        id: contextMenu

        anchor.item: delegate
        popupCatcher: shelfWindow.popupCatcher
        entry: delegate.entry
        appName: delegate.appName
        toplevels: delegate.toplevels
        pinned: delegate.pinned
        onPinToggled: {
            const id = delegate.entry.id;
            ShelfSettings.pinnedApps = delegate.pinned ? ShelfSettings.pinnedApps.filter(p => p !== id) : [...ShelfSettings.pinnedApps, id];
        }
    }
}
