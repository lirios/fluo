// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import Fluo.Services.AccountsService

import qs.Modules.Login

LoginSurface {
    id: lockSurface

    // The account that is locked is the current one
    card {
        userName: LockScreenState.userDisplayName
        iconSource: Accounts.currentUser?.iconSource ?? ""
        busy: LockScreenState.authenticating
        failed: LockScreenState.failed
        errorMessage: LockScreenState.errorMessage
    }

    Connections {
        target: lockSurface.card

        function onSubmitted(answer: string) {
            LockScreenState.authenticate(answer);
        }

        function onEdited() {
            LockScreenState.reset();
        }

        function onCancelled() {
            LockScreenState.reset();
        }
    }
}
