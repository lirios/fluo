// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import QtQuick.Layouts
import QtQuick.Effects
import Quickshell
import Quickshell.Wayland
import Fluid as MD

import qs.Modules.Background

Rectangle {
    id: lockSurface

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
            lockSurface.state = "login";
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
                lockSurface.state = "clock";
            else
                lockSurface.state = "login";
        }
    }
}
