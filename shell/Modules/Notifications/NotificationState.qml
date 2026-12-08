// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

pragma Singleton

import QtQuick
import Quickshell
import Quickshell.Services.Notifications

// Owns the notification server. Notifications stay tracked, and listed in the
// notification center, until dismissed; their popups come and go.
Singleton {
    id: root

    // Notifications received and not yet dismissed, oldest first
    readonly property var history: server.trackedNotifications.values
    readonly property int count: history.length

    // Notifications currently shown as popups
    property var popups: []

    // Only critical notifications pop up while set
    property bool doNotDisturb: false

    // The open notification center, if any: nothing pops up while it lists
    // the notifications already
    property var openCenter: null

    onDoNotDisturbChanged: {
        if (doNotDisturb)
            popups = popups.filter(n => n.urgency === NotificationUrgency.Critical);
    }

    onOpenCenterChanged: {
        if (!openCenter)
            return;

        for (const notification of popups.slice())
            hidePopup(notification);
    }

    function showPopup(notification) {
        if (openCenter || popups.includes(notification))
            return;
        if (doNotDisturb && notification.urgency !== NotificationUrgency.Critical)
            return;

        popups = popups.concat([notification]);
    }

    // Takes the popup away. Transient notifications are not kept around.
    function hidePopup(notification) {
        popups = popups.filter(n => n !== notification);
        if (notification.transient)
            notification.expire();
    }

    function clear() {
        for (const notification of Array.from(history))
            notification.dismiss();
    }

    NotificationServer {
        id: server

        actionsSupported: true
        actionIconsSupported: true
        bodySupported: true
        bodyMarkupSupported: true
        bodyImagesSupported: true
        bodyHyperlinksSupported: true
        imageSupported: true
        persistenceSupported: true
        inlineReplySupported: true

        onNotification: notification => {
            notification.tracked = true;

            notification.closed.connect(() => {
                root.popups = root.popups.filter(n => n !== notification);
            });

            // An application replacing its notification gets a new popup
            const replaced = () => root.showPopup(notification);
            notification.summaryChanged.connect(replaced);
            notification.bodyChanged.connect(replaced);

            root.showPopup(notification);

            // Never shown and not to be kept
            if (notification.transient && !root.popups.includes(notification))
                notification.expire();
        }
    }
}
