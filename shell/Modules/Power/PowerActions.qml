// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

pragma Singleton

import QtQuick
import Quickshell
import Fluo.Services.Computer

// What the user can do with the power of the computer. The actions that need
// to be confirmed have the title, text, confirmText and anywayText of the
// dialog, and the run() function to call, for PowerState.request(). Logging
// out is in SessionActions.
Singleton {
    readonly property var restart: ({
            title: qsTr("Restart?"),
            text: qsTr("The computer will restart"),
            confirmText: qsTr("Restart"),
            anywayText: qsTr("Restart anyway"),
            run: () => Computer.reboot()
        })

    readonly property var shutDown: ({
            title: qsTr("Shut down?"),
            text: qsTr("The computer will shut down"),
            confirmText: qsTr("Shut down"),
            anywayText: qsTr("Shut down anyway"),
            run: () => Computer.powerOff()
        })
}
