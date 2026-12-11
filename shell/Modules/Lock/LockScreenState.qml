// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

pragma Singleton

import QtQuick
import Quickshell
import Quickshell.Io
import Quickshell.Services.Pam
import Fluo.Services.AccountsService
import Fluo.Session

Singleton {
    id: lockScreenState

    // Kept when the shell reloads
    property alias locked: persisted.locked
    readonly property bool authenticating: pam.active
    property bool failed: false
    readonly property string errorMessage: failed ? private.lastErrorMessage : ""
    property string pendingPassword: ""
    // Falls back to the environment when AccountsService is not available
    readonly property string userDisplayName: Accounts.currentUser?.displayName || (Quickshell.env("USER") ?? "")
    // Picked once, so every screen shows the same fallback avatar color
    readonly property real avatarSeed: Math.random()

    signal unlocked

    PersistentProperties {
        id: persisted

        reloadableId: "lockScreenState"

        // Whether the session is currently locked
        property bool locked: false

        // Whether the shell has started before, which a reload has
        property bool started: false
    }

    // The compositor stays locked if the shell goes away, so a restarted shell
    // locks again when the compositor says so. Only the first start does: a
    // reload keeps the state it had. This runs once the state is restored, since
    // the lock must not be asked for and then undone.
    Component.onCompleted: Qt.callLater(() => {
        if (persisted.started)
            return;
        persisted.started = true;
        if (Quickshell.env("FLUO_SESSION_LOCKED") === "1")
            lockScreenState.lock();
    })

    // Locking asked for from outside the shell, through logind: with
    // loginctl, by applications with ScreenSaver.Lock, and before the system
    // sleeps. logind checks with polkit who may unlock.
    Connections {
        target: Session

        function onLockRequested() {
            lockScreenState.lock();
        }

        function onUnlockRequested() {
            lockScreenState.unlock();
        }
    }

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
