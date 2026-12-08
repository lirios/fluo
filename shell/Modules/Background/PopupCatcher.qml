// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import Quickshell
import Quickshell.Wayland

import qs.Components

// Parent of all shell windows. While a popup or context menu is open, covers
// every screen with a transparent window below them, so that presses on other
// applications reach the shell and the popup's close policy decides what they
// do. Otherwise the compositor would close the popup on any of them.
Scope {
    id: root

    Variants {
        model: Quickshell.screens

        PanelWindow {
            required property ShellScreen modelData

            screen: modelData
            // Always mapped, and input-transparent while no popup is open
            visible: true
            mask: Region {
                item: PopupState.current !== null ? catcher : null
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
                    onPressed: PopupState.pressOutside()
                    onReleased: PopupState.releaseOutside()
                }
            }
        }
    }
}
