// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import Quickshell
import Quickshell.Wayland
import Fluid as MD

import qs.Components

// On-screen display, or system overlay: feedback for the volume and brightness
// keys in the middle of the screen, above everything and taking no input
PanelWindow {
    id: osd

    // Room around the card for its shadow
    readonly property real shadowMargin: MD.Tokens.measurement.space200

    // Where the user is when it appears
    property ShellScreen chosenScreen: null
    property bool shown: false

    // Without anchors, the compositor centers it
    screen: ActiveScreen.present(chosenScreen)

    WlrLayershell.layer: WlrLayer.Overlay
    WlrLayershell.namespace: "fluo:osd"
    exclusionMode: ExclusionMode.Ignore
    mask: Region {}

    implicitWidth: card.implicitWidth + shadowMargin * 2
    implicitHeight: card.implicitHeight + shadowMargin * 2

    color: "transparent"

    // The window stays mapped until the card has faded out
    visible: shown || card.opacity > 0

    Connections {
        target: OsdState

        function onShownChanged() {
            // Before the window is mapped
            if (OsdState.shown)
                osd.chosenScreen = ActiveScreen.screen;
            osd.shown = OsdState.shown;
        }
    }

    OsdCard {
        id: card

        anchors.centerIn: parent

        iconName: OsdState.iconName
        text: OsdState.text
        progressVisible: OsdState.progressVisible
        value: OsdState.value

        opacity: osd.shown ? 1 : 0

        Behavior on opacity {
            NumberAnimation {
                duration: MD.Tokens.motion.animation.expressiveFastEffects.duration
                easing.type: Easing.BezierSpline
                easing.bezierCurve: MD.Tokens.motion.animation.expressiveFastEffects.bezierCurve
            }
        }
    }
}
