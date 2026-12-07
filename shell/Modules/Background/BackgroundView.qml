// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

pragma ComponentBehavior: Bound

import QtQuick
import Fluid as MD

// Background with an animated transition between modes
Item {
    id: view

    required property int mode
    property color primaryColor
    property color secondaryColor
    property url imageSource
    property int imageFillMode
    property url shaderSource

    readonly property alias transitioning: transition.running

    // Modes of the incoming and outgoing layers
    // -1 until there is one
    property int shownMode: -1
    property int previousMode: -1
    property real progress: 1

    Component.onCompleted: shownMode = mode

    onModeChanged: {
        // Nothing to transition from during creation
        if (shownMode < 0)
            return;

        previousMode = shownMode;
        shownMode = mode;
        transition.restart();
    }

    NumberAnimation {
        id: transition

        target: view
        property: "progress"
        from: 0
        to: 1
        duration: MD.Tokens.motion.duration.long4
        easing.type: Easing.BezierSpline
        easing.bezierCurve: {
            const curve = MD.Tokens.motion.easing.emphasized;
            return [curve.x1, curve.y1, curve.x2, curve.y2, 1, 1];
        }
    }

    BackgroundContent {
        anchors.fill: parent
        mode: view.shownMode
        primaryColor: view.primaryColor
        secondaryColor: view.secondaryColor
        imageSource: view.imageSource
        imageFillMode: view.imageFillMode
    }

    // Outgoing background, on top only while the transition runs
    BackgroundContent {
        anchors.fill: parent
        visible: view.transitioning
        mode: view.previousMode
        primaryColor: view.primaryColor
        secondaryColor: view.secondaryColor
        imageSource: view.imageSource
        imageFillMode: view.imageFillMode

        layer.enabled: view.transitioning
        layer.effect: ShaderEffect {
            readonly property real progress: view.progress
            readonly property real softness: 0.15
            readonly property real aspectRatio: width / Math.max(height, 1)

            fragmentShader: view.shaderSource
        }
    }
}
