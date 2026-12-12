// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

pragma Singleton

import QtQuick
import Quickshell
import Fluo.Services.Computer
import Fluo.Session

// What the user can do with the power of the computer. The actions that need
// to be confirmed have the title, text and confirmText of the dialog, and the
// run() function to call, for PowerState.request().
Singleton {
    id: actions

    // Not set when the shell runs under another compositor
    readonly property string compositorPid: Quickshell.env("FLUO_COMPOSITOR_PID") ?? ""

    // Without fluo-session, ending the compositor ends the session
    readonly property bool canLogout: Session.canLogout || compositorPid !== ""

    readonly property var restart: ({
            title: qsTr("Restart?"),
            text: qsTr("The computer will restart"),
            confirmText: qsTr("Restart"),
            run: () => Computer.reboot()
        })

    readonly property var shutDown: ({
            title: qsTr("Shut down?"),
            text: qsTr("The computer will shut down"),
            confirmText: qsTr("Shut down"),
            run: () => Computer.powerOff()
        })

    readonly property var logOut: ({
            title: qsTr("Log out?"),
            text: qsTr("You will be logged out"),
            confirmText: qsTr("Log out"),
            run: () => {
                if (Session.canLogout)
                    Session.logout();
                else
                    Quickshell.execDetached(["kill", "-TERM", actions.compositorPid]);
            }
        })
}
