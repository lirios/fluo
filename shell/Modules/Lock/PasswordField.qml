// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import QtQuick.Layouts
import Fluid as MD

MD.TextField {
    id: passwordField

    signal authenticationRequested

    property bool passwordVisible: false

    function reset() {
        passwordField.text = "";
        passwordField.forceActiveFocus();
    }

    focus: true

    enabled: !LockScreenState.authenticating
    placeholderText: qsTr("Enter your password")
    inputMethodHints: Qt.ImhSensitiveData | Qt.ImhNoPredictiveText | Qt.ImhNoAutoUppercase
    echoMode: passwordVisible ? MD.TextField.Normal : MD.TextField.Password

    supportingText: LockScreenState.authenticating ? qsTr("Authenticating...") : ""
    error: LockScreenState.failed
    errorText: LockScreenState.failed ? LockScreenState.errorMessage || qsTr("Authentication failed") : ""

    trailing: Row {
        MD.IconButton {
            icon.name: passwordField.passwordVisible ? "visibility_off" : "visibility"
            onClicked: {
                passwordField.passwordVisible = !passwordField.passwordVisible;
                passwordField.forceActiveFocus();
            }
        }

        MD.IconButton {
            icon.name: "send"
            onClicked: {
                passwordField.authenticationRequested();
            }
        }
    }
}
