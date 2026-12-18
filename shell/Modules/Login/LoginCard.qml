// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import QtQuick.Layouts
import Fluid as MD

ColumnLayout {
    id: loginCard

    // The account that logs in, as the avatar and the name show it
    property string userName
    property url iconSource
    // What is shown instead of the picture of the account, such as a list of
    // accounts to pick from
    property Component picker: null
    // An answer is being checked
    property bool busy: false
    property bool failed: false
    property string errorMessage: ""
    // What the answer is for, when more than the password is asked
    property string prompt: ""
    property bool secret: true

    // The user gave an answer
    signal submitted(string answer)
    // The user changed the answer after a failure
    signal edited
    // The user pressed Escape
    signal cancelled
    signal keyPressed(KeyEvent event)

    function authenticate() {
        if (passwordField.text.length > 0) {
            loginCard.submitted(passwordField.text);
            passwordField.forceActiveFocus();
        }
    }

    // Empties the answer and takes the keyboard to it
    function reset() {
        passwordField.reset();
    }

    // Empties the answer, leaving the keyboard where it is
    function clear() {
        passwordField.text = "";
    }

    function focusAnswer() {
        passwordField.forceActiveFocus();
    }

    // Whether the keyboard is in what `picker` made
    readonly property bool pickerFocused: pictureLoader.item?.activeFocus ?? false

    onFailedChanged: {
        if (failed) {
            shakeAnimation.restart();
            passwordField.reset();
        }
    }

    Component.onCompleted: {
        passwordField.forceActiveFocus();
    }

    spacing: MD.Tokens.measurement.space200
    implicitWidth: Math.max(400, pictureLoader.implicitWidth)

    Loader {
        id: pictureLoader

        Layout.alignment: Qt.AlignHCenter

        sourceComponent: loginCard.picker ?? profilePicture
    }

    Component {
        id: profilePicture

        ProfilePicture {
            source: loginCard.iconSource
            name: loginCard.userName
        }
    }

    MD.Label {
        Layout.alignment: Qt.AlignHCenter

        visible: text !== ""
        typescale: MD.Tokens.typescale.headlineLarge
        text: loginCard.userName
        color: Qt.rgba(1, 1, 1, 0.75)
    }

    PasswordField {
        id: passwordField

        Layout.alignment: Qt.AlignHCenter
        Layout.preferredWidth: 400

        busy: loginCard.busy
        failed: loginCard.failed
        errorMessage: loginCard.errorMessage
        secret: loginCard.secret
        placeholderText: loginCard.prompt || (secret ? qsTr("Enter your password") : "")

        Keys.onPressed: event => {
            if (event.key === Qt.Key_Escape) {
                loginCard.cancelled();
                loginCard.reset();
            }
            loginCard.keyPressed(event);
        }

        onTextChanged: {
            if (loginCard.failed && text.length > 0)
                loginCard.edited();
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
