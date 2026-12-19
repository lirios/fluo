// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import Fluid as MD

// Material 3 linear progress indicator, which Fluid does not have: the active
// part and the rest of the track with a gap between them, and a stop indicator
// at the end
Item {
    id: progressBar

    // From 0 to 1
    property real value: 0

    readonly property real thickness: 8
    readonly property real gap: 4
    readonly property real stopSize: 4

    // The value on screen, which follows the value
    property real position: value

    // Where the active part ends
    readonly property real activeWidth: position > 0 ? thickness + (width - thickness) * position : 0
    readonly property real trackStart: position > 0 ? activeWidth + gap : 0

    implicitHeight: thickness

    Accessible.role: Accessible.ProgressBar
    Accessible.name: Math.round(value * 100) + "%"

    Behavior on position {
        NumberAnimation {
            duration: MD.Tokens.motion.animation.expressiveFastEffects.duration
            easing.type: Easing.BezierSpline
            easing.bezierCurve: MD.Tokens.motion.animation.expressiveFastEffects.bezierCurve
        }
    }

    Rectangle {
        x: progressBar.trackStart
        width: Math.max(0, progressBar.width - x)
        height: parent.height
        radius: height / 2
        visible: width > 0
        color: MD.Style.secondaryContainerColor
    }

    Rectangle {
        width: progressBar.activeWidth
        height: parent.height
        radius: height / 2
        visible: width > 0
        color: MD.Style.primaryColor
    }

    Rectangle {
        x: progressBar.width - width - (parent.height - height) / 2
        anchors.verticalCenter: parent.verticalCenter
        width: progressBar.stopSize
        height: width
        radius: width / 2
        visible: progressBar.trackStart + progressBar.thickness <= progressBar.width
        color: MD.Style.primaryColor
    }
}
