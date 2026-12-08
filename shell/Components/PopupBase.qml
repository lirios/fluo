// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import Quickshell

// Popup window that grabs the input and closes as its close policy says. Base
// of Popup and ContextMenu.
PopupWindow {
    id: popupBase

    default property alias popupData: scope.data

    // What the user can do to close the popup, with the flags of
    // ClosePolicy. Outside means anywhere but the popup and the
    // item it is anchored to, which is left to open and close it. Switching
    // windows closes the popup in any case.
    property int closePolicy: ClosePolicy.CloseOnPressOutside | ClosePolicy.CloseOnEscape

    // Closes the popup if its close policy has this flag
    function dismiss(flag) {
        if (closePolicy & flag)
            visible = false;
    }

    onVisibleChanged: {
        if (visible)
            PopupState.track(popupBase);
    }

    color: "transparent"
    grabFocus: true

    FocusScope {
        id: scope

        anchors.fill: parent
        focus: true

        // Reaches here unless the content handles it first
        Keys.onEscapePressed: popupBase.dismiss(ClosePolicy.CloseOnEscape)
    }
}
