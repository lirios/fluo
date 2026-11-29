// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import QtQuick.Layouts
import Quickshell
import Quickshell.Wayland
import Fluid as MD

import qs.Theme

Variants {
    id: shelf

    required property var popupCatcher

    model: Quickshell.screens

    PanelWindow {
        id: shelfWindow

        required property ShellScreen modelData

        // Desktop entry IDs, in display order; changed at runtime by pinning.
        property var pinnedApps: ["org.gnome.Console",]

        readonly property var popupCatcher: shelf.popupCatcher

        screen: modelData
        color: "transparent"
        // The window extends above the shelf so that icons can bounce outside
        // of it. That area is transparent, reserves no space and ignores input.
        implicitHeight: Theme.shelfHeight + Theme.shelfBounceHeight
        exclusiveZone: Theme.shelfHeight
        mask: Region {
            item: shelfBackground
        }
        WlrLayershell.namespace: "fluo:shelf"

        anchors {
            bottom: true
            left: true
            right: true
        }

        // Close on press: delegates open their menus on release (tapped),
        // which must not be dismissed by the same click
        TapHandler {
            acceptedButtons: Qt.AllButtons
            onPressedChanged: {
                if (pressed)
                    shelfWindow.popupCatcher.close();
            }
        }

        Rectangle {
            id: shelfBackground

            anchors.left: parent.left
            anchors.right: parent.right
            anchors.bottom: parent.bottom
            height: Theme.shelfHeight
            color: MD.Style.primaryContainerColor

            RowLayout {
                anchors.fill: parent
                spacing: 0

                TaskBar {
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                }

                ShelfStatusArea {
                    Layout.alignment: Qt.AlignRight
                    Layout.leftMargin: Theme.shelfPadding
                    Layout.rightMargin: Theme.shelfPadding
                }
            }
        }
    }
}
