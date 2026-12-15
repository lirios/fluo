// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

pragma ComponentBehavior: Bound

import QtQuick
import Fluid as MD
import Fluo.Services.AccountsService
import io.liri.Fluo.Settings

ModulePage {
    id: page

    signal userPicked(UserAccount user)
    signal addRequested

    title: qsTr("Users")

    SettingsGroup {
        width: parent.width
        visible: Accounts.currentUser === null

        InfoRow {
            text: qsTr("Not available")
            supportingText: qsTr("The accounts service does not answer")
        }
    }

    SettingsGroup {
        width: parent.width
        title: qsTr("Your account")
        visible: Accounts.currentUser !== null

        UserRow {
            user: Accounts.currentUser
            onClicked: page.userPicked(Accounts.currentUser)
        }
    }

    SettingsGroup {
        width: parent.width
        title: qsTr("Other accounts")
        visible: Accounts.currentUser !== null

        Repeater {
            model: Accounts.users

            delegate: UserRow {
                id: row

                // The current user is above
                visible: row.user !== Accounts.currentUser
                onClicked: page.userPicked(row.user)
            }
        }

        MD.ListItem {
            width: parent?.width ?? 0
            segmented: true
            text: UserCreator.busy ? qsTr("Creating the account…") : qsTr("Add user")
            enabled: page.unlocked && !UserCreator.busy
            leading: MD.Symbol {
                name: MD.Symbols.personAdd
                iconWidth: 40
                iconHeight: 24
            }
            onClicked: page.addRequested()
        }
    }

    // The password of a new account is set once the list shows again
    ErrorLabel {
        text: UserCreator.errorMessage
    }
}
