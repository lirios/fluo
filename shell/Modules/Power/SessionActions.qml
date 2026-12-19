// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

pragma Singleton

import QtQuick
import Quickshell
import Fluo.Session

// The power actions that need a session, apart from PowerActions so that the
// greeter, which has none, can use those
Singleton {
    id: actions

    // Not set when the shell runs under another compositor
    readonly property string compositorPid: Quickshell.env("FLUO_COMPOSITOR_PID") ?? ""

    // Without fluo-session, ending the compositor ends the session
    readonly property bool canLogout: Session.canLogout || compositorPid !== ""

    readonly property var logOut: ({
            title: qsTr("Log out?"),
            text: qsTr("You will be logged out"),
            confirmText: qsTr("Log out"),
            anywayText: qsTr("Log out anyway"),
            run: anyway => {
                if (Session.canLogout && anyway)
                    Session.forceLogout();
                else if (Session.canLogout)
                    Session.logout();
                else
                    Quickshell.execDetached(["kill", "-TERM", actions.compositorPid]);
            }
        })
}
