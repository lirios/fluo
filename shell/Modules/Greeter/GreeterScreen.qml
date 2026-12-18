// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import QtQuick.Layouts
import Fluid as MD

import qs.Modules.Login
import qs.Theme

LoginSurface {
    id: screen

    // Whether the login card is here, and not only the background
    required property bool primary

    // The user chosen in the list is the one that logs in. Without any account,
    // the card asks for the name, like any other question.
    card {
        visible: screen.primary
        userName: GreeterState.displayName
        picker: Component {
            UserList {
                users: GreeterState.users
                currentUserName: GreeterState.userName
                maximumWidth: screen.width - 2 * MD.Tokens.measurement.space400
                // A click on the clock must not pick an account unseen
                enabled: screen.state === "login"

                onPicked: (userName, clicked) => {
                    GreeterState.pickUser(userName);
                    if (clicked)
                        screen.card.focusAnswer();
                }
                onConfirmed: screen.card.focusAnswer()
            }
        }
        busy: GreeterState.busy
        failed: GreeterState.failed
        errorMessage: GreeterState.errorMessage
        prompt: GreeterState.userName ? GreeterState.prompt : qsTr("User name")
        secret: GreeterState.userName !== "" && !GreeterState.echo
    }

    Connections {
        target: screen.card

        function onSubmitted(answer: string) {
            if (GreeterState.userName)
                GreeterState.respond(answer);
            else
                GreeterState.pickUser(answer);
        }

        function onEdited() {
            GreeterState.clearFailure();
        }

        function onCancelled() {
            GreeterState.clearFailure();
        }
    }

    Connections {
        target: GreeterState

        // What was typed for one account is not for another
        function onUserNameChanged() {
            screen.card.clear();
        }

        // Takes the keyboard to the card as soon as there is one to answer
        function onWaitingChanged() {
            if (!GreeterState.waiting)
                return;
            // A further question starts from an empty answer
            if (GreeterState.answered)
                screen.card.clear();
            if (!screen.card.pickerFocused)
                screen.card.focusAnswer();
        }
    }

    MD.Label {
        anchors {
            horizontalCenter: parent.horizontalCenter
            bottom: parent.bottom
            bottomMargin: MD.Tokens.measurement.space400
        }

        visible: !GreeterState.available
        typescale: MD.Tokens.typescale.titleMedium
        text: GreeterState.unavailableMessage
        color: Qt.rgba(1, 1, 1, 0.75)
    }

    // The shelf of the shell, without a background
    Item {
        visible: screen.primary
        anchors {
            left: parent.left
            right: parent.right
            bottom: parent.bottom
        }
        height: Theme.shelfHeight

        RowLayout {
            anchors {
                right: parent.right
                rightMargin: Theme.shelfPadding
                verticalCenter: parent.verticalCenter
            }
            spacing: MD.Tokens.measurement.space50

            SessionPill {
                onClosed: screen.card.focusAnswer()
            }

            PowerPill {
                onClosed: screen.card.focusAnswer()
            }
        }
    }
}
