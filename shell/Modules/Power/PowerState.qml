// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

pragma Singleton

import QtQuick
import Quickshell

import Fluo.Services.Computer

// Power action waiting to be confirmed, shared between the places asking for it
// and the dialog confirming it
Singleton {
    id: powerState

    // The applications that hold back logging out, as {who, why}
    property var logoutBlockers: []
    // Those that hold back switching users
    property var switchUserBlockers: []

    // Where the last confirmation was asked for
    property ShellScreen screen: null

    // Emitted to ask for confirmation. The action has the title, text and
    // confirmText of the dialog, the anywayText for when applications hold it
    // back, and the run(anyway) function to call.
    signal requested(var action, ShellScreen screen)

    // The name of an application that holds something back
    function nameOf(who: string): string {
        return DesktopEntries.byId(who)?.name ?? who;
    }

    // The names of those, for a single line
    function namesOf(blockers: var): string {
        return blockers.map(blocker => powerState.nameOf(blocker.who)).join(", ");
    }

    function request(action: var, screen: ShellScreen) {
        powerState.screen = screen;
        powerState.requested(action, screen);
    }

    Connections {
        target: Computer

        function onRequestFailed(action: string, errorName: string, errorMessage: string) {
            console.warn("Power action", action, "failed:", errorMessage);
        }
    }
}
