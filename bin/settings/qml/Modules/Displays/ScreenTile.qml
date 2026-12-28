// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import Fluid as MD
import Fluo.Services.Screens
import io.liri.Fluo.Settings

// A screen on the desktop. It follows the pointer while it is dragged, and then
// goes to the nearest place that is next to another one.
Rectangle {
    id: tile

    required property string name
    required property string modelName
    required property bool builtIn
    required property bool shown
    required property int desktopX
    required property int desktopY
    required property int desktopWidth
    required property int desktopHeight

    property real factor
    property bool selected
    // How far it was dragged
    property point offset

    readonly property color contentColor: selected ? MD.Style.onPrimaryContainerColor : MD.Style.onSurfaceColor

    signal chosen

    function choose() {
        tile.forceActiveFocus();
        tile.chosen();
    }

    // With a gap between it and the next one
    x: (desktopX - Screens.desktop.x) * factor + offset.x + 1
    y: (desktopY - Screens.desktop.y) * factor + offset.y + 1
    z: area.pressed ? 1 : 0
    width: desktopWidth * factor - 2
    height: desktopHeight * factor - 2
    visible: shown
    radius: MD.Tokens.shape.cornerValueSmall
    color: selected ? MD.Style.primaryContainerColor : MD.Style.surfaceContainerHighestColor
    border.width: activeFocus ? 3 : 1
    border.color: activeFocus || selected ? MD.Style.primaryColor : MD.Style.outlineColor

    activeFocusOnTab: true
    Accessible.role: Accessible.Button
    Accessible.name: ScreenNames.title(name, modelName, builtIn)
    Accessible.description: qsTr("Use the arrow keys to put it on another side of the other displays")
    Accessible.onPressAction: tile.chosen()

    Keys.onSpacePressed: tile.chosen()
    Keys.onReturnPressed: tile.chosen()
    Keys.onLeftPressed: Screens.placeBeside(tile.name, Screens.Left)
    Keys.onRightPressed: Screens.placeBeside(tile.name, Screens.Right)
    Keys.onUpPressed: Screens.placeBeside(tile.name, Screens.Above)
    Keys.onDownPressed: Screens.placeBeside(tile.name, Screens.Below)

    Column {
        anchors.centerIn: parent
        width: parent.width - 16

        MD.Symbol {
            anchors.horizontalCenter: parent.horizontalCenter
            visible: tile.height > 72
            name: ScreenNames.symbol(tile.builtIn)
            color: tile.contentColor
        }

        MD.Label {
            width: parent.width
            text: tile.builtIn ? ScreenNames.title(tile.name, tile.modelName, true) : tile.modelName || tile.name
            textFormat: Text.PlainText
            typescale: MD.Tokens.typescale.labelMedium
            color: tile.contentColor
            horizontalAlignment: Text.AlignHCenter
            elide: Text.ElideRight
        }
    }

    MouseArea {
        id: area

        // Where it was pressed, in the coordinates of the arrangement, as the
        // tile itself moves
        property point start

        anchors.fill: parent
        // The page would scroll instead
        preventStealing: true
        cursorShape: pressed ? Qt.ClosedHandCursor : Qt.OpenHandCursor
        onPressed: mouse => {
            area.start = area.mapToItem(tile.parent, mouse.x, mouse.y);
            tile.choose();
        }
        onPositionChanged: mouse => {
            const at = area.mapToItem(tile.parent, mouse.x, mouse.y);
            tile.offset = Qt.point(at.x - area.start.x, at.y - area.start.y);
        }
        onReleased: {
            // Copies, as the point itself is the one of the property
            const x = tile.offset.x;
            const y = tile.offset.y;
            tile.offset = Qt.point(0, 0);
            // A click is not meant to move it
            if (Math.hypot(x, y) >= Application.styleHints.startDragDistance)
                Screens.moveTo(tile.name, tile.desktopX + x / tile.factor, tile.desktopY + y / tile.factor);
        }
        onCanceled: tile.offset = Qt.point(0, 0)
    }
}
