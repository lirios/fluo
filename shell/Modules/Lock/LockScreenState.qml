// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

pragma Singleton

import QtQuick
import Quickshell
import Quickshell.Io
import Quickshell.Services.Pam
import Fluo.Services.AccountsService

Singleton {
    id: lockScreenState

    property bool locked: false
    readonly property bool authenticating: pam.active
    property bool failed: false
    readonly property string errorMessage: failed ? private.lastErrorMessage : ""
    property string pendingPassword: ""
    // Falls back to the environment when AccountsService is not available
    readonly property string userDisplayName: Accounts.currentUser?.displayName || (Quickshell.env("USER") ?? "")
    // Picked once, so every screen shows the same fallback avatar color
    readonly property real avatarSeed: Math.random()

    signal unlocked

    QtObject {
        id: private

        property string lastErrorMessage: ""
    }

    function lock() {
        if (!lockScreenState.locked) {
            lockScreenState.locked = true;
            reset();
        }
    }

    function unlock() {
        lockScreenState.locked = false;
        reset();
    }

    function authenticate(password: string) {
        if (lockScreenState.authenticating)
            return;

        lockScreenState.pendingPassword = password;
        lockScreenState.failed = false;

        pam.start();
    }

    function reset() {
        lockScreenState.failed = false;
        private.lastErrorMessage = "";
    }

    PamContext {
        id: pam

        // Its best to have a custom pam config for quickshell, as the system one
        // might not be what your interface expects, and break in some way.
        // This currently supports only password.
        configDirectory: "pam"
        config: "password.conf"

        onCompleted: result => {
            if (result === PamResult.Success) {
                lockScreenState.unlock();
            } else {
                lockScreenState.failed = true;
            }
        }

        onPamMessage: {
            if (pam.responseRequired) {
                // Handle PAM message that requires a response
                pam.respond(lockScreenState.pendingPassword);
                lockScreenState.pendingPassword = "";
            }
        }

        onError: error => {
            private.lastErrorMessage = error;
        }
    }

    IpcHandler {
        target: "lockScreen"

        function lock(): void {
            lockScreenState.lock();
        }
        function isLocked(): bool {
            return lockScreenState.locked;
        }
    }
}
