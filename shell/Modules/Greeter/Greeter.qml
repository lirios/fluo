// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import Quickshell
import Quickshell.Wayland

import qs.Components

// One window over each screen. The greeter owns the display, so there is
// nothing to lock out: the windows only need to take the keyboard. They are
// below the overlay layer, where the confirmation dialog opens.
Variants {
    model: Quickshell.screens

    PanelWindow {
        id: window

        required property ShellScreen modelData

        // The login card is on one screen only, so the keyboard has one place to go
        readonly property bool primary: modelData === Quickshell.screens[0]

        screen: modelData
        exclusionMode: ExclusionMode.Ignore
        color: "black"
        WlrLayershell.layer: WlrLayer.Top
        WlrLayershell.namespace: "fluo:greeter"
        WlrLayershell.keyboardFocus: primary ? WlrKeyboardFocus.Exclusive : WlrKeyboardFocus.None

        anchors {
            top: true
            bottom: true
            left: true
            right: true
        }

        // Closes the popup of a pill on a press elsewhere
        OutsidePressWatcher {}

        GreeterScreen {
            anchors.fill: parent
            primary: window.primary
        }
    }
}
