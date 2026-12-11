// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import Quickshell
import Fluid as MD

// Plain tooltip shown in its own popup window, so that it is not clipped by
// the window of the item it describes. Set anchor.item to the item to describe
// and active to when the tooltip is wanted, for instance while it is hovered.
// It is never shown while a popup or context menu grabs the input.
PopupWindow {
    id: toolTip

    property string text

    property bool active: false

    // Time in milliseconds the tooltip must stay active before it is shown
    property int delay: 500

    // Set once the delay has elapsed, cleared as soon as the tooltip is no
    // longer active
    property bool shown: false

    // A popup grabbing the input keeps the pointer from what is outside of it,
    // which would still look hovered. Tooltips within the popup, or within a
    // window anchored to it, are still shown.
    readonly property bool _wanted: active && (PopupState.current === null || _withinPopup(PopupState.current))

    function _withinPopup(popup) {
        let window = anchor.item?.QsWindow.window ?? anchor.window;
        while (window) {
            if (window === popup)
                return true;
            window = window.anchor?.window ?? window.anchor?.item?.QsWindow.window ?? null;
        }
        return false;
    }

    on_WantedChanged: {
        if (!_wanted)
            shown = false;
    }

    // The window stays mapped until the exit animation is over
    visible: shown || surface.opacity > 0
    color: "transparent"

    // Never takes input, so that it cannot steal the pointer from its anchor
    mask: Region {}

    anchor.edges: Edges.Top
    anchor.gravity: Edges.Top

    // The margin is applied to the anchor rect, hence negative to leave a gap
    anchor.margins.top: -MD.Tokens.toolTip.anchorSpacing

    implicitWidth: Math.max(MD.Tokens.toolTip.minimumWidth, Math.min(MD.Tokens.toolTip.plainMaximumWidth, Math.ceil(label.implicitWidth) + MD.Tokens.toolTip.plainHorizontalPadding * 2))
    implicitHeight: Math.max(MD.Tokens.toolTip.minimumHeight, Math.ceil(label.implicitHeight) + MD.Tokens.toolTip.plainVerticalPadding * 2)

    Timer {
        interval: toolTip.delay
        running: toolTip._wanted && toolTip.text !== ""
        onTriggered: toolTip.shown = true
    }

    Item {
        id: surface

        anchors.fill: parent
        transformOrigin: Item.Bottom
        opacity: toolTip.shown ? 1 : 0
        scale: toolTip.shown ? 1 : MD.Tokens.toolTip.closedScale

        MD.Style.theme: toolTip.anchor.item ? toolTip.anchor.item.MD.Style.theme : MD.Style.System

        // Same motion as Fluid's PlainToolTip: the scale springs in, while
        // the opacity settles quickly. Entering and leaving use the same curves.
        Behavior on opacity {
            NumberAnimation {
                duration: 150
                easing.type: Easing.BezierSpline
                easing.bezierCurve: [0.31, 0.94, 0.34, 1.0, 1.0, 1.0]
            }
        }

        Behavior on scale {
            NumberAnimation {
                duration: 350
                easing.type: Easing.BezierSpline
                easing.bezierCurve: [0.42, 1.67, 0.21, 0.90, 1.0, 1.0]
            }
        }

        Rectangle {
            anchors.fill: parent
            color: MD.Style.inverseSurfaceColor
            topLeftRadius: MD.Tokens.toolTip.plainContainerShape.topLeft
            topRightRadius: MD.Tokens.toolTip.plainContainerShape.topRight
            bottomLeftRadius: MD.Tokens.toolTip.plainContainerShape.bottomLeft
            bottomRightRadius: MD.Tokens.toolTip.plainContainerShape.bottomRight

            MD.Label {
                id: label

                x: MD.Tokens.toolTip.plainHorizontalPadding
                y: MD.Tokens.toolTip.plainVerticalPadding
                width: parent.width - MD.Tokens.toolTip.plainHorizontalPadding * 2
                text: toolTip.text
                typescale: MD.Tokens.typescale.bodySmall
                color: MD.Style.inverseOnSurfaceColor
                wrapMode: Text.Wrap
                Accessible.ignored: true
            }
        }
    }
}
