// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import Quickshell
import Quickshell.Wayland

Scope {
    WlSessionLock {
        id: sessionLock

        locked: LockScreenState.locked

        onLockedChanged: {
            LockScreenState.locked = sessionLock.locked;
        }

        WlSessionLockSurface {
            color: "black"

            LockSurface {
                anchors.fill: parent
            }
        }
    }
}
