// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import QtQuick.Layouts
import Fluid as MD

ColumnLayout {
    id: loginCard

    signal keyPressed(KeyEvent event)

    function authenticate() {
        if (passwordField.text.length > 0) {
            LockScreenState.authenticate(passwordField.text);
            passwordField.forceActiveFocus();
        }
    }

    function reset() {
        LockScreenState.reset();
        passwordField.reset();
    }

    Connections {
        target: LockScreenState

        function onFailedChanged() {
            if (LockScreenState.failed) {
                shakeAnimation.restart();
                passwordField.reset();
            }
        }
    }

    Component.onCompleted: {
        passwordField.forceActiveFocus();
    }

    spacing: MD.Tokens.measurement.space200
    implicitWidth: 400

    ProfilePicture {
        Layout.alignment: Qt.AlignHCenter
    }

    MD.Label {
        Layout.alignment: Qt.AlignHCenter

        typescale: MD.Tokens.typescale.headlineLarge
        text: LockScreenState.userDisplayName
        color: Qt.rgba(1, 1, 1, 0.75)
    }

    PasswordField {
        id: passwordField

        Layout.fillWidth: true

        Keys.onPressed: event => {
            if (event.key === Qt.Key_Escape)
                loginCard.reset();
            loginCard.keyPressed(event);
        }

        onTextChanged: {
            if (LockScreenState.failed && text.length > 0) {
                LockScreenState.reset();
            }
        }

        onAccepted: {
            authenticate();
        }

        onAuthenticationRequested: {
            authenticate();
        }
    }

    SequentialAnimation {
        id: shakeAnimation

        // The card is anchored with centerIn, so animate the anchor offset rather than x
        NumberAnimation {
            target: loginCard
            property: "anchors.horizontalCenterOffset"
            to: -12
            duration: 50
            easing.type: Easing.OutQuad
        }

        SequentialAnimation {
            loops: 3

            NumberAnimation {
                target: loginCard
                property: "anchors.horizontalCenterOffset"
                to: 12
                duration: 80
                easing.type: Easing.InOutQuad
            }

            NumberAnimation {
                target: loginCard
                property: "anchors.horizontalCenterOffset"
                to: -12
                duration: 80
                easing.type: Easing.InOutQuad
            }
        }

        NumberAnimation {
            target: loginCard
            property: "anchors.horizontalCenterOffset"
            to: 0
            duration: 50
            easing.type: Easing.InQuad
        }
    }
}
