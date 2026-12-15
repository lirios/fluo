// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import QtQuick.Dialogs
import QtCore
import Fluid as MD
import Fluo.Services.AccountsService
import io.liri.Fluo.Settings

// The settings of one account. AccountsService asks polkit, which asks the user
// to authenticate for what needs it.
ModulePage {
    id: page

    required property UserAccount user
    readonly property bool isCurrentUser: user !== null && user === Accounts.currentUser
    // What went wrong with the last change
    property string errorMessage
    // Whether the user was asked about the files of the account to remove
    property bool removing
    property bool passwordChanged

    function change(apply: var) {
        if (!page.user)
            return;
        page.errorMessage = "";
        apply(page.user);
    }

    function failed(errorName: string, errorMessage: string) {
        page.errorMessage = errorMessage || errorName;
        nameField.text = Qt.binding(() => page.user?.realName ?? "");
        emailField.text = Qt.binding(() => page.user?.email ?? "");
    }

    title: user?.displayName ?? ""

    Connections {
        target: page.user

        function onRequestFailed(method: string, errorName: string, errorMessage: string) {
            page.failed(errorName, errorMessage);
        }

        function onPasswordSet() {
            page.passwordChanged = true;
        }
    }

    Connections {
        target: Accounts

        function onRequestFailed(method: string, errorName: string, errorMessage: string) {
            if (method === "DeleteUser")
                page.failed(errorName, errorMessage);
        }
    }

    FileDialog {
        id: pictureDialog

        title: qsTr("Choose a picture")
        currentFolder: StandardPaths.writableLocation(StandardPaths.PicturesLocation)
        nameFilters: [qsTr("Pictures (%1)").arg("*.png *.jpg *.jpeg")]
        onAccepted: {
            const path = decodeURIComponent(selectedFile.toString().replace(/^file:\/\//, ""));
            page.change(user => user.setIconFile(path));
        }
    }

    ErrorLabel {
        text: page.errorMessage
    }

    Column {
        width: parent.width
        spacing: 8

        UserAvatar {
            anchors.horizontalCenter: parent.horizontalCenter
            size: 96
            source: page.user?.iconSource ?? ""
        }

        MD.Button {
            anchors.horizontalCenter: parent.horizontalCenter
            type: MD.Button.Type.Tonal
            enabled: page.canEditDetails
            text: qsTr("Change picture")
            onClicked: pictureDialog.open()
        }
    }

    // Your own picture, name and email are yours to change
    readonly property bool canEditDetails: isCurrentUser || unlocked

    SettingsGroup {
        width: parent.width
        title: page.isCurrentUser ? qsTr("Your account") : qsTr("Account")

        InfoRow {
            text: qsTr("User name")
            supportingText: page.user?.userName ?? ""
        }

        ComboRow {
            enabled: page.unlocked
            text: qsTr("Account type")
            value: page.user?.accountType ?? UserAccount.Standard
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
            onChosen: value => page.change(user => user.setAccountType(value))
        }

        SwitchRow {
            enabled: page.unlocked
            text: qsTr("Automatic login")
            supportingText: qsTr("Log in without asking for a password")
            checked: page.user?.automaticLogin ?? false
            onSwitched: value => page.change(user => user.setAutomaticLogin(value))
        }
    }

    SettingsGroup {
        width: parent.width
        title: qsTr("Details")
        rowSpacing: 8

        MD.TextField {
            id: nameField

            width: parent.width
            enabled: page.canEditDetails
            label: qsTr("Full name")
            text: page.user?.realName ?? ""
            onEditingFinished: {
                if (page.user && text !== page.user.realName)
                    page.change(user => user.setRealName(text));
            }
        }

        MD.TextField {
            id: emailField

            width: parent.width
            enabled: page.canEditDetails
            label: qsTr("Email")
            inputMethodHints: Qt.ImhEmailCharactersOnly
            text: page.user?.email ?? ""
            onEditingFinished: {
                if (page.user && text !== page.user.email)
                    page.change(user => user.setEmail(text));
            }
        }
    }

    SettingsGroup {
        width: parent.width
        title: qsTr("Password")
        rowSpacing: 8
        enabled: page.unlocked

        NewPasswordFields {
            id: passwordFields

            width: parent.width
            onEdited: page.passwordChanged = false
        }

        MD.Label {
            width: parent.width
            visible: page.passwordChanged
            text: qsTr("Password changed")
            color: MD.Style.primaryColor
            wrapMode: Text.WordWrap
        }

        MD.Button {
            anchors.right: parent.right
            type: MD.Button.Type.Tonal
            text: qsTr("Change password")
            enabled: passwordFields.valid
            onClicked: {
                const password = passwordFields.password;
                page.passwordChanged = false;
                page.change(user => user.setPassword(password));
                passwordFields.clear();
            }
        }
    }

    // One cannot remove the account one is using
    SettingsGroup {
        width: parent.width
        visible: !page.isCurrentUser
        rowSpacing: 8
        enabled: page.unlocked

        MD.Button {
            visible: !page.removing
            type: MD.Button.Type.Outlined
            text: qsTr("Remove account")
            onClicked: page.removing = true
        }

        MD.Label {
            width: parent.width
            visible: page.removing
            text: qsTr("Remove %1? You can keep the home folder and the mail of the account, or delete them for good.").arg(page.user?.displayName ?? "")
            textFormat: Text.PlainText
            wrapMode: Text.WordWrap
        }

        Flow {
            width: parent.width
            visible: page.removing
            spacing: 8

            MD.Button {
                type: MD.Button.Type.Text
                text: qsTr("Cancel")
                onClicked: page.removing = false
            }

            MD.Button {
                type: MD.Button.Type.Outlined
                text: qsTr("Remove and keep files")
                onClicked: {
                    page.removing = false;
                    page.change(user => Accounts.deleteUser(user.userId, false));
                }
            }

            MD.Button {
                type: MD.Button.Type.Tonal
                text: qsTr("Remove and delete files")
                onClicked: {
                    page.removing = false;
                    page.change(user => Accounts.deleteUser(user.userId, true));
                }
            }
        }
    }
}
