// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import QtQuick.Layouts
import Quickshell
import Quickshell.Services.Notifications
import Quickshell.Wayland

import Fluid as MD

import qs.Components

Scope {
    PanelWindow {
        id: window

        // Where the user is when the first one appears. The next ones join it.
        property ShellScreen chosenScreen: null
        property bool empty: true

        screen: ActiveScreen.present(chosenScreen)

        anchors {
            top: true
            bottom: true
            right: true
        }
        margins {
            top: MD.Tokens.measurement.space200
            bottom: MD.Tokens.measurement.space200
            left: MD.Tokens.measurement.space200
            right: MD.Tokens.measurement.space200
        }

        WlrLayershell.layer: WlrLayer.Top
        WlrLayershell.namespace: "fluo:notifications"

        implicitWidth: 380
        implicitHeight: Math.max(1, listView.contentHeight)

        color: "transparent"
        exclusionMode: ExclusionMode.Ignore

        // The window spans the height of the screen: take input only where the
        // notifications are, leaving the rest to what is below
        mask: Region {
            item: inputArea
        }

        OutsidePressWatcher {}

        Connections {
            target: NotificationState

            function onPopupsChanged() {
                const empty = NotificationState.popups.length === 0;
                if (window.empty && !empty)
                    window.chosenScreen = ActiveScreen.screen;
                window.empty = empty;
            }
        }

        Item {
            id: inputArea

            x: listView.x
            y: listView.y
            width: listView.width
            height: Math.min(listView.contentHeight, listView.height)
        }

        ListView {
            id: listView

            anchors.fill: parent
            anchors.margins: MD.Tokens.measurement.space200

            spacing: MD.Tokens.measurement.space100

            // New notifications push the older ones to the bottom
            verticalLayoutDirection: ListView.TopToBottom

            // Disable manual scrolling
            interactive: false

            model: ScriptModel {
                values: NotificationState.popups
            }

            delegate: NotificationsCard {
                required property Notification modelData

                notification: modelData
            }

            // When a notification enters or exits, the others slide with a spring
            displaced: Transition {
                SpringAnimation {
                    properties: "y"
                    spring: 3.0
                    damping: 0.32
                    epsilon: 0.25
                }
            }
        }
    }
}
