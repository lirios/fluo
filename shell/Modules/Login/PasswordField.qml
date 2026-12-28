// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import QtQuick.Layouts
import Fluid as MD

MD.TextField {
    id: passwordField

    signal authenticationRequested

    // Whether it waits for the answer to a PAM or greetd question
    property bool busy: false
    property bool failed: false
    property string errorMessage: ""
    // False for answers that are not secret, such as a user name
    property bool secret: true
    property bool passwordVisible: false
    // False when something else submits the answer, besides Return
    property bool submitButton: true

    function reset() {
        passwordField.text = "";
        passwordField.passwordVisible = false;
        passwordField.forceActiveFocus();
    }

    focus: true

    enabled: !busy
    placeholderText: secret ? qsTr("Enter your password") : ""
    inputMethodHints: Qt.ImhSensitiveData | Qt.ImhNoPredictiveText | Qt.ImhNoAutoUppercase
    echoMode: passwordVisible || !secret ? MD.TextField.Normal : MD.TextField.Password

    supportingText: busy ? qsTr("Authenticating...") : ""
    error: failed
    errorText: failed ? errorMessage || qsTr("Authentication failed") : ""

    trailing: Row {
        MD.IconButton {
            visible: passwordField.secret
            type: MD.IconButton.Type.Standard
            contentColor: passwordField.trailingContentColor
            disabledContentColor: passwordField.trailingContentColor
            icon.name: passwordField.passwordVisible ? "visibility_off" : "visibility"
            onClicked: {
                passwordField.passwordVisible = !passwordField.passwordVisible;
                passwordField.forceActiveFocus();
            }
        }

        MD.IconButton {
            visible: passwordField.submitButton
            icon.name: "send"
            onClicked: {
                passwordField.authenticationRequested();
            }
        }
    }
}
