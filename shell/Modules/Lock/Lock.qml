// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import Quickshell
import Quickshell.Wayland
import Fluo.Session

Scope {
    WlSessionLock {
        id: sessionLock

        locked: LockScreenState.locked

        onLockedChanged: {
            LockScreenState.locked = sessionLock.locked;
        }

        // Locked for logind once the compositor says every screen is covered,
        // which also lets the system go to sleep
        Binding {
            target: Session
            property: "lockedHint"
            value: sessionLock.secure
        }

        WlSessionLockSurface {
            color: "black"

            LockSurface {
                anchors.fill: parent
            }
        }
    }
}
