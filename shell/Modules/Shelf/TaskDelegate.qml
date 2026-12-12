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
    // Undefined when the settings schema is not installed
    readonly property var pinnedApps: ShelfSettings.pinnedApps ?? []
    readonly property bool pinned: !!entry && pinnedApps.includes(entry.id)
    readonly property string appId: toplevels[0]?.appId ?? modelData
    readonly property string appName: entry?.name ?? appId
    readonly property string iconSource: Quickshell.iconPath(entry ? entry.icon : appId, true) || Quickshell.iconPath("application-x-executable", true)

    // Set when the shelf launches the application, until its first window
    // appears or the launch times out
    property bool starting: false

    // Maximum number of running indicator dots, one per window
    readonly property int maxWindowDots: 4

    // Set by a press, to keep the tooltip hidden until the pointer leaves
    property bool toolTipDismissed: false

    checked: active

    // Where the icon is, so that windows are minimized into it
    readonly property rect iconRect: {
        // Evaluated again whenever the icon moves within the shelf
        iconWatcher.transform;
        return shelfWindow.itemRect(delegate);
    }

    function publishIconRect() {
        for (const toplevel of toplevels)
            toplevel.setRectangle(shelfWindow, iconRect);
    }

    onIconRectChanged: publishIconRect()
    onToplevelsChanged: publishIconRect()
    Component.onCompleted: publishIconRect()

    TransformWatcher {
        id: iconWatcher

        a: delegate
        b: shelfWindow.contentItem
    }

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
        PopupState.close();

        if (delegate.running) {
            const action = TaskTracker.clickAction(delegate.toplevels);
            if (action.minimize) {
                action.toplevel.minimized = true;
            } else {
                action.toplevel.minimized = false;
                action.toplevel.activate();
            }
        } else {
            if (AppStarter.start(delegate.entry, null))
                delegate.starting = true;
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

        // Running indicator: one dot per window, up to maxWindowDots. The dot
        // of the focused window is highlighted and minimized windows are dimmed.
        Row {
            anchors.horizontalCenter: parent.horizontalCenter
            anchors.bottom: parent.bottom
            anchors.bottomMargin: 1
            spacing: 3

            Repeater {
                model: Math.min(delegate.toplevels.length, delegate.maxWindowDots)

                Rectangle {
                    id: dot

                    required property int index
                    readonly property var toplevel: delegate.toplevels[index]

                    width: 4
                    height: 4
                    radius: 2
                    color: dot.toplevel?.activated ? MD.Style.onSurfaceColor : MD.Style.onSurfaceVariantColor
                    opacity: dot.toplevel?.minimized ? 0.5 : 1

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
        }
    }

    ToolTip {
        anchor.item: delegate
        text: delegate.appName
        active: delegate.hovered && !delegate.toolTipDismissed
    }

    ShelfContextMenu {
        id: contextMenu

        anchor.item: delegate
        entry: delegate.entry
        appName: delegate.appName
        toplevels: delegate.toplevels
        pinned: delegate.pinned
        onPinToggled: {
            const id = delegate.entry.id;
            ShelfSettings.pinnedApps = delegate.pinned ? delegate.pinnedApps.filter(p => p !== id) : [...delegate.pinnedApps, id];
        }
    }
}
