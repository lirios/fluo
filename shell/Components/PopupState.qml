// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

pragma Singleton

import QtQuick
import Quickshell

// Shared by all popups and context menus, so that only one of them is open at
// a time and presses elsewhere in the shell reach it
Singleton {
    id: root

    // The open popup or context menu, if any
    property var current: null

    // Closes the popup that was open: xdg-shell doesn't allow a second one to
    // grab the input next to it
    function track(popup) {
        if (current && current !== popup)
            current.visible = false;
        current = popup;
    }

    // Closes the open popup, whatever its close policy
    function close() {
        if (current)
            current.visible = false;
        current = null;
    }

    function pressOutside() {
        current?.dismiss(ClosePolicy.CloseOnPressOutside);
    }

    // The release of a press that was outside the open popup
    function releaseOutside() {
        current?.dismiss(ClosePolicy.CloseOnReleaseOutside);
    }

    // Popups can also be closed by their own actions or by the compositor
    Connections {
        target: root.current

        function onVisibleChanged() {
            if (root.current && !root.current.visible)
                root.current = null;
        }
    }
}
