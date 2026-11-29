// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import Quickshell
import Quickshell.Wayland
import Fluid as MD

import qs.Settings
import "TaskTracker.js" as TaskTracker

Item {
    ListView {
        anchors.horizontalCenter: parent.horizontalCenter
        width: Math.min(contentWidth, parent.width)
        height: parent.height
        orientation: Qt.Horizontal
        spacing: 8
        interactive: contentWidth > width

        model: ScriptModel {
            // One task per application, identified by its application key:
            // pinned apps first, then running apps that are not pinned
            values: TaskTracker.listApplications(ShelfSettings.pinnedApps, ToplevelManager.toplevels.values, DesktopEntries.applications.values, name => DesktopEntries.heuristicLookup(name))
        }

        header: ShelfLauncher {}

        delegate: TaskDelegate {}

        add: Transition {
            ParallelAnimation {
                NumberAnimation {
                    property: "opacity"
                    to: 1
                    from: 0
                    duration: 250
                }
                NumberAnimation {
                    properties: "y"
                    to: 0
                    from: height
                    duration: 250
                }
            }
        }

        move: Transition {
            SequentialAnimation {
                PauseAnimation {
                    duration: 250
                }
                NumberAnimation {
                    properties: "x,y"
                    duration: 250
                }
            }
        }

        moveDisplaced: Transition {
            SequentialAnimation {
                PauseAnimation {
                    duration: 250
                }
                NumberAnimation {
                    properties: "x,y"
                    duration: 250
                }
            }
        }

        remove: Transition {
            ParallelAnimation {
                NumberAnimation {
                    property: "opacity"
                    to: 0
                    duration: 250
                }
                NumberAnimation {
                    properties: "y"
                    to: height
                    duration: 250
                }
            }
        }

        removeDisplaced: Transition {
            SequentialAnimation {
                PauseAnimation {
                    duration: 250
                }
                NumberAnimation {
                    properties: "x,y"
                    duration: 250
                }
            }
        }
    }
}
