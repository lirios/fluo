// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import Fluid as MD
import Fluo.Services.AccountsService
import io.liri.Fluo.Settings

ModulePage {
    id: page

    property int accountType: UserAccount.Standard
    property int passwordMode: UserAccount.SetAtLogin
    // What useradd takes everywhere
    readonly property bool userNameValid: /^[a-z_][a-z0-9_-]{0,31}$/.test(userNameField.text)
    readonly property bool valid: nameField.text.trim() !== "" && userNameValid && (passwordMode !== UserAccount.Regular || passwordFields.valid)

    title: qsTr("Add user")

    Component.onCompleted: UserCreator.clearError()

    Connections {
        target: UserCreator

        function onCreated() {
            page.backRequested();
        }
    }

    ErrorLabel {
        text: UserCreator.errorMessage
    }

    SettingsGroup {
        width: parent.width
        rowSpacing: 8
        enabled: page.unlocked

        MD.TextField {
            id: nameField

            width: parent.width
            label: qsTr("Full name")
        }

        MD.TextField {
            id: userNameField

            width: parent.width
            label: qsTr("User name")
            inputMethodHints: Qt.ImhNoAutoUppercase | Qt.ImhNoPredictiveText
            error: text !== "" && !page.userNameValid
            errorText: qsTr("Use lowercase letters, digits, - and _, starting with a letter")
        }
    }

    SettingsGroup {
        width: parent.width
        enabled: page.unlocked

        ComboRow {
            text: qsTr("Account type")
            value: page.accountType
            options: [
                {
                    value: UserAccount.Standard,
                    text: qsTr("Standard")
                },
                {
                    value: UserAccount.Administrator,
                    text: qsTr("Administrator")
                }
            ]
            onChosen: value => page.accountType = value
        }

        ComboRow {
            text: qsTr("Password")
            value: page.passwordMode
            options: [
                {
                    value: UserAccount.SetAtLogin,
                    text: qsTr("Set at the next login")
                },
                {
                    value: UserAccount.Regular,
                    text: qsTr("Set now")
                },
                {
                    value: UserAccount.NoPassword,
                    text: qsTr("No password")
                }
            ]
            onChosen: value => page.passwordMode = value
        }
    }

    NewPasswordFields {
        id: passwordFields

        width: parent.width
        visible: page.passwordMode === UserAccount.Regular
        enabled: page.unlocked
    }

    MD.Button {
        anchors.right: parent.right
        type: MD.Button.Type.Tonal
        text: UserCreator.busy ? qsTr("Creating…") : qsTr("Create account")
        enabled: page.unlocked && page.valid && !UserCreator.busy
        onClicked: UserCreator.create(userNameField.text, nameField.text.trim(), page.accountType, page.passwordMode, passwordFields.password)
    }
}
