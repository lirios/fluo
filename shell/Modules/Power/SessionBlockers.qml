// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import Quickshell
import Fluo.Session

import qs.Components

// Tells the power dialogs who holds back logging out and switching users, and
// asks again when a logout was called off. Not for the greeter, which has no
// session.
Scope {
    Binding {
        target: PowerState
        property: "logoutBlockers"
        value: Session.logoutBlockers
    }

    Binding {
        target: PowerState
        property: "switchUserBlockers"
        value: Session.switchUserBlockers
    }

    Connections {
        target: Session

        function onLogoutBlocked() {
            PowerState.request(SessionActions.logOut, PowerState.screen ?? ActiveScreen.screen);
        }
    }
}
