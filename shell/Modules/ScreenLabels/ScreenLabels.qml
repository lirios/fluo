// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import Quickshell
import Quickshell.Wayland
import Fluid as MD
import Fluo.ScreenLabels as Labels

// The name of each screen in its corner, while the Displays settings are used.
// A single screen needs none.
Variants {
    model: Labels.ScreenLabels.wanted && Quickshell.screens.length > 1 ? Quickshell.screens : []

    PanelWindow {
        id: window

        required property ShellScreen modelData

        // Room around the card for its shadow
        readonly property real shadowMargin: MD.Tokens.measurement.space200

        screen: modelData
        color: "transparent"
        focusable: false
        // It stays clear of the panels, and takes no input
        exclusiveZone: 0
        mask: Region {}

        WlrLayershell.layer: WlrLayer.Overlay
        WlrLayershell.namespace: "fluo:screen-label"

        implicitWidth: label.implicitWidth + shadowMargin * 2
        implicitHeight: label.implicitHeight + shadowMargin * 2

        anchors {
            top: true
            left: true
        }

        ScreenLabel {
            id: label

            anchors.centerIn: parent
            // Long names do not go over the edge of the screen
            width: Math.min(implicitWidth, window.width - window.shadowMargin * 2)
            // The screen goes before its window does
            connector: window.modelData?.name ?? ""
            modelName: window.modelData?.model ?? ""
        }
    }
}
