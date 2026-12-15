// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

pragma ComponentBehavior: Bound

import QtQuick
import Fluo.Services.AccountsService
import Fluo.Services.Polkit

// The list of the accounts, and over it the page of one of them or of a new one
Item {
    id: module

    // Whether there is a list of modules to go back to
    property bool showBack
    property UserAccount selected
    property bool adding
    readonly property bool subpage: adding || selected !== null

    signal backRequested

    // What AccountsService asks polkit for to change other accounts. The pages
    // are locked until the user has authenticated.
    AuthorizedAction {
        id: authorization

        actionId: "org.freedesktop.accounts.user-administration"
    }

    function closeSubpage() {
        module.adding = false;
        module.selected = null;
    }

    UserList {
        anchors.fill: parent
        visible: !module.subpage
        authorization: authorization
        showBack: module.showBack
        onBackRequested: module.backRequested()
        onUserPicked: user => module.selected = user
        onAddRequested: module.adding = true
    }

    // Closes by itself when the account is deleted, which clears `selected`
    Loader {
        anchors.fill: parent
        active: module.selected !== null

        sourceComponent: UserPage {
            user: module.selected
            authorization: authorization
            showBack: true
            onBackRequested: module.closeSubpage()
        }
    }

    Loader {
        anchors.fill: parent
        active: module.adding

        sourceComponent: AddUserPage {
            authorization: authorization
            showBack: true
            onBackRequested: module.closeSubpage()
        }
    }
}
