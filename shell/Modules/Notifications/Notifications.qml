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
    NotificationServer {
        id: server

        actionsSupported: true
        actionIconsSupported: true
        bodySupported: true
        bodyMarkupSupported: true
        bodyImagesSupported: true
        bodyHyperlinksSupported: true
        imageSupported: true
        persistenceSupported: false
        inlineReplySupported: true

        onNotification: notification => {
            notification.tracked = true;
        }
    }

    PanelWindow {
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

            model: server.trackedNotifications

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
