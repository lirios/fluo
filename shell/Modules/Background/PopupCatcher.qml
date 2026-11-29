// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import Quickshell
import Quickshell.Wayland

// Parent of all shell windows. Keeps track of the open popup and, while one
// is open, covers every screen with a transparent window that closes it on
// any press outside the popup.
Scope {
    id: root

    property var openPopup: null

    function track(popup) {
        if (openPopup && openPopup !== popup)
            openPopup.visible = false;
        openPopup = popup;
    }

    function close() {
        if (openPopup)
            openPopup.visible = false;
        openPopup = null;
    }

    // Popups can also be closed by their own actions or by the popup grab
    Connections {
        target: root.openPopup

        function onVisibleChanged() {
            if (root.openPopup && !root.openPopup.visible)
                root.openPopup = null;
        }
    }

    Variants {
        model: Quickshell.screens

        PanelWindow {
            required property ShellScreen modelData

            screen: modelData
            // Always mapped, and input-transparent while no popup is open: hiding a
            // layer surface makes the compositor reject the commit that unmaps it
            visible: true
            mask: Region {
                item: root.openPopup !== null ? catcher : null
            }
            focusable: false
            exclusionMode: ExclusionMode.Ignore
            color: "transparent"
            WlrLayershell.layer: WlrLayer.Top
            WlrLayershell.namespace: "fluo:popup-catcher"

            anchors {
                top: true
                bottom: true
                left: true
                right: true
            }

            Item {
                id: catcher

                anchors.fill: parent

                // Not a TapHandler: closing clears the mask before the release
                // arrives, which would leave its pressed state stuck and stop
                // it from reporting the next press
                MouseArea {
                    anchors.fill: parent
                    acceptedButtons: Qt.AllButtons
                    onPressed: root.close()
                }
            }
        }
    }
}
