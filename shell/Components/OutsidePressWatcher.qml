// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import Quickshell

// Reports presses and releases on a shell window to the open popup. Add it to
// every window that is above the popup catcher.
//
// It covers the window, above its content: a handler below would not see the
// presses that buttons accept. Events still reach what is underneath.
Item {
    id: watcher

    anchors.fill: parent
    z: 1

    // Unlike a TapHandler, it doesn't give up when the pointer is dragged
    PointHandler {
        id: handler

        // Popup that the current press is outside of
        property var popup: null

        // Where the pointer was last, as the position is reset on release
        property point lastPosition

        function isOnAnchor(openPopup) {
            const item = openPopup.anchor.item;
            if (!item || item.QsWindow.window !== watcher.QsWindow.window)
                return false;

            return item.contains(item.mapFromItem(null, lastPosition.x, lastPosition.y));
        }

        acceptedButtons: Qt.AllButtons

        onPointChanged: {
            if (active)
                lastPosition = point.scenePosition;
        }

        // Presses are reported right away: delegates open their menus on
        // release, which must not be dismissed by the same click
        onActiveChanged: {
            if (active) {
                lastPosition = point.scenePosition;
                const openPopup = PopupState.current;
                popup = openPopup && !isOnAnchor(openPopup) ? openPopup : null;
                if (popup)
                    PopupState.pressOutside();
            } else {
                // Both ends of the click have to be outside
                if (popup && popup === PopupState.current && !isOnAnchor(popup))
                    PopupState.releaseOutside();
                popup = null;
            }
        }
    }
}
