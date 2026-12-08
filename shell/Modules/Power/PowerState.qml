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

    // Emitted to ask for confirmation. The action has the title, text and
    // confirmText of the dialog, and the run() function to call.
    signal requested(var action, ShellScreen screen)

    function request(action: var, screen: ShellScreen) {
        powerState.requested(action, screen);
    }

    Connections {
        target: Computer

        function onRequestFailed(action: string, errorName: string, errorMessage: string) {
            console.warn("Power action", action, "failed:", errorMessage);
        }
    }
}
