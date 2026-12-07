// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import Quickshell
import Quickshell.Wayland
import Fluid as MD

// Window that dims one screen and blocks input to everything below it while
// shown, and is invisible and input-transparent otherwise. Children are drawn
// above the scrim.
PanelWindow {
    id: window

    property bool shown: false

    default property alias contentData: surface.data

    signal escapePressed

    // Presses and releases on the scrim, in window coordinates
    signal scrimPressed
    signal scrimReleased(real x, real y)

    color: "transparent"
    exclusionMode: ExclusionMode.Ignore
    WlrLayershell.layer: WlrLayer.Overlay
    WlrLayershell.namespace: "fluo:modal-dialog"
    mask: Region {
        item: window.shown ? surface : null
    }

    anchors {
        top: true
        bottom: true
        left: true
        right: true
    }

    FocusScope {
        id: surface

        anchors.fill: parent
        focus: true
        enabled: window.shown
        opacity: window.shown ? 1 : 0
        visible: opacity > 0

        Keys.onEscapePressed: window.escapePressed()

        Behavior on opacity {
            NumberAnimation {
                duration: MD.Tokens.motion.animation.expressiveFastEffects.duration
                easing.type: Easing.BezierSpline
                easing.bezierCurve: MD.Tokens.motion.animation.expressiveFastEffects.bezierCurve
            }
        }

        Rectangle {
            anchors.fill: parent
            color: MD.Style.scrimColor
            opacity: 0.32
        }

        // Swallows the input on the scrim
        MouseArea {
            anchors.fill: parent
            acceptedButtons: Qt.AllButtons
            hoverEnabled: true
            onPressed: window.scrimPressed()
            onReleased: mouse => window.scrimReleased(mouse.x, mouse.y)
            onWheel: wheel => wheel.accepted = true
        }
    }
}
