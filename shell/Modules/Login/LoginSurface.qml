// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import QtQuick.Effects

import qs.Modules.Background

// A blurred background with a clock, and the login card in its place once a
// key is pressed or the screen is clicked. The lock screen and the greeter
// both show it.
Rectangle {
    id: loginSurface

    readonly property alias card: login

    color: "black"

    ConfiguredBackground {
        id: background

        anchors.fill: parent
    }

    MultiEffect {
        source: background
        anchors.fill: background

        // Blur
        blurEnabled: true
        blurMax: 64

        // Full blur intensity (0.0 to 1.0)
        blur: 1.0

        // Slight darkening (-1.0 to 1.0)
        brightness: -0.25
    }

    state: "clock"
    states: [
        State {
            name: "clock"

            PropertyChanges {
                target: clock
                opacity: 1
            }
            PropertyChanges {
                target: login
                opacity: 0
            }
        },
        State {
            name: "login"

            PropertyChanges {
                target: login
                opacity: 1
            }
            PropertyChanges {
                target: clock
                opacity: 0
            }
        }
    ]
    transitions: Transition {
        NumberAnimation {
            properties: "opacity"
            duration: 250
            easing.type: Easing.InOutQuad
        }
    }

    TapHandler {
        acceptedButtons: Qt.AllButtons
        onTapped: {
            loginSurface.state = "login";
        }
    }

    Clock {
        id: clock

        anchors.centerIn: parent
        opacity: 0
    }

    LoginCard {
        id: login

        anchors.centerIn: parent
        opacity: 0

        onKeyPressed: event => {
            if (event.key === Qt.Key_Escape)
                loginSurface.state = "clock";
            else
                loginSurface.state = "login";
        }
    }
}
