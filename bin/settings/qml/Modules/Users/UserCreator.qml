// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

pragma Singleton

import QtQml
import Fluo.Services.AccountsService

// Creates an account and then gives it its password. It outlives the pages, so
// that leaving the module while polkit asks does not leave an account without one.
QtObject {
    id: creator

    // What was asked, until the account exists
    property var pending: null
    readonly property bool busy: pending !== null
    property UserAccount account
    property string errorMessage

    signal created

    function clearError() {
        creator.errorMessage = "";
    }

    function create(userName: string, realName: string, accountType: int, passwordMode: int, password: string) {
        creator.errorMessage = "";
        creator.pending = {
            userName: userName,
            passwordMode: passwordMode,
            password: password
        };
        Accounts.createUser(userName, realName, accountType);
    }

    readonly property Connections accountsConnections: Connections {
        target: Accounts

        function onUserCreated(user: UserAccount) {
            const wanted = creator.pending;
            if (!wanted || user.userName !== wanted.userName)
                return;
            creator.pending = null;
            creator.account = user;
            // Setting a password also makes the account use it
            if (wanted.passwordMode === UserAccount.Regular)
                user.setPassword(wanted.password);
            else
                user.setPasswordMode(wanted.passwordMode);
            creator.created();
        }

        function onRequestFailed(method: string, errorName: string, errorMessage: string) {
            if (method !== "CreateUser" || !creator.pending)
                return;
            creator.pending = null;
            creator.errorMessage = errorMessage || errorName;
        }
    }

    readonly property Connections accountConnections: Connections {
        target: creator.account

        function onRequestFailed(method: string, errorName: string, errorMessage: string) {
            if (method === "SetPassword" || method === "SetPasswordMode")
                creator.errorMessage = errorMessage || errorName;
        }
    }
}
