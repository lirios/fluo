// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import Fluid as MD

import qs.Settings

// Renders the background of a single mode
Rectangle {
    id: content

    // A value of BackgroundSettings.Mode
    property int mode
    property color primaryColor
    property color secondaryColor
    property alias imageSource: wallpaper.source
    property alias imageFillMode: wallpaper.fillMode

    // Material 3 Expressive effects motion for color changes
    component EffectsColorAnimation: ColorAnimation {
        duration: MD.Tokens.motion.animation.expressiveSlowEffects.duration
        easing.type: Easing.BezierSpline
        easing.bezierCurve: MD.Tokens.motion.animation.expressiveSlowEffects.bezierCurve
    }

    color: primaryColor

    Behavior on color {
        EffectsColorAnimation {}
    }

    Rectangle {
        anchors.fill: parent
        visible: content.mode === BackgroundSettings.Mode.HorizontalGradient || content.mode === BackgroundSettings.Mode.VerticalGradient
        gradient: Gradient {
            orientation: content.mode === BackgroundSettings.Mode.VerticalGradient ? Gradient.Vertical : Gradient.Horizontal

            GradientStop {
                position: 0
                color: content.primaryColor

                Behavior on color {
                    EffectsColorAnimation {}
                }
            }
            GradientStop {
                position: 1
                color: content.secondaryColor

                Behavior on color {
                    EffectsColorAnimation {}
                }
            }
        }
    }

    // Stays loaded in every mode, so it is ready when a transition starts
    Image {
        id: wallpaper

        anchors.fill: parent
        asynchronous: true
        visible: content.mode === BackgroundSettings.Mode.Wallpaper
    }
}
