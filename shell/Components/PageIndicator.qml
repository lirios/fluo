// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

// Meant to move to Fluid: it only depends on Qt Quick Templates and Fluid
//
// Not "pragma ComponentBehavior: Bound": T.PageIndicator sets the "pressed"
// context property of its delegates, which bound components don't allow
import QtQuick
import QtQuick.Templates as T
import Fluid as MD

/*!
    \class PageIndicator
    \brief A row of dots showing the current page among a number of pages.

    The dot of the current page stretches into a pill. Material 3 has no page
    indicator specification, hence this follows its color roles and its
    expressive motion.

    Set \c interactive to let users pick a page by clicking on its dot, and
    apply the change from \c onCurrentIndexChanged:

    \code
    PageIndicator {
        interactive: true
        count: view.count
        currentIndex: view.currentIndex
        onCurrentIndexChanged: view.currentIndex = currentIndex
    }
    \endcode
*/
T.PageIndicator {
    id: control

    // Component metrics, to become MD.Tokens.pageIndicator in Fluid
    readonly property real dotSize: MD.Tokens.measurement.space100
    readonly property real activeDotWidth: MD.Tokens.measurement.space300
    readonly property real dotSpacing: MD.Tokens.measurement.space100
    readonly property real targetSize: MD.Tokens.measurement.space300
    readonly property real disabledOpacity: 0.38

    implicitWidth: Math.max(implicitBackgroundWidth + leftInset + rightInset, implicitContentWidth + leftPadding + rightPadding)
    implicitHeight: Math.max(implicitBackgroundHeight + topInset + bottomInset, implicitContentHeight + topPadding + bottomPadding)

    // Dots are spaced by their own targets, leaving no gaps between them
    spacing: 0

    // Unbound delegate, see the top of the file
    // qmllint disable unqualified prefixed-import-type
    delegate: Item {
        id: target

        required property int index
        readonly property bool current: index === control.currentIndex

        objectName: "pageIndicatorTarget"
        implicitWidth: dot.width + control.dotSpacing
        implicitHeight: control.targetSize

        HoverHandler {
            id: hover

            enabled: control.interactive
            cursorShape: Qt.PointingHandCursor
        }

        Rectangle {
            id: dot

            objectName: "pageIndicatorDot"
            anchors.centerIn: parent
            width: target.current ? control.activeDotWidth : control.dotSize
            height: control.dotSize
            radius: height / 2

            color: {
                if (!control.enabled)
                    return control.MD.Style.onSurfaceColor;
                if (target.current)
                    return control.MD.Style.primaryColor;
                return hover.hovered ? control.MD.Style.onSurfaceVariantColor : control.MD.Style.outlineColor;
            }
            opacity: control.enabled ? 1 : control.disabledOpacity

            Behavior on width {
                NumberAnimation {
                    duration: MD.Tokens.motion.animation.expressiveFastSpatial.duration
                    easing.type: Easing.BezierSpline
                    easing.bezierCurve: MD.Tokens.motion.animation.expressiveFastSpatial.bezierCurve
                }
            }

            Behavior on color {
                enabled: control.enabled

                ColorAnimation {
                    duration: MD.Tokens.motion.duration.short4
                }
            }
        }
    }
    // qmllint enable unqualified prefixed-import-type

    contentItem: Row {
        spacing: control.spacing
        layoutDirection: control.mirrored ? Qt.RightToLeft : Qt.LeftToRight

        Repeater {
            model: control.count
            delegate: control.delegate
        }
    }
}
