// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

pragma ComponentBehavior: Bound

import QtQuick
import Fluid as MD

import qs.Modules.Login

// The pictures of the accounts, side by side, with the chosen one as large as
// the one of the lock screen. The arrow keys move to the next one when the list
// has the keyboard.
ListView {
    id: list

    // The accounts to pick from
    property var users: []
    property string currentUserName
    // It scrolls when the pictures need more
    property real maximumWidth: 880

    // The chosen picture is as large as ProfilePicture is by itself
    readonly property int chosenSize: 256
    readonly property int otherSize: 96
    readonly property int chosenWidth: chosenSize + 16
    readonly property int otherWidth: otherSize + 48
    readonly property int currentUser: users.findIndex(user => user.userName === currentUserName)

    // An account was clicked, or reached with the keyboard
    signal picked(string userName, bool clicked)
    // Return was pressed, to go on to the password
    signal confirmed

    function step(offset: int) {
        const row = Math.max(0, Math.min(list.users.length - 1, list.currentUser + offset));
        if (row !== list.currentUser)
            list.picked(list.users[row].userName, false);
    }

    implicitWidth: count > 0 ? Math.min(chosenWidth + (count - 1) * otherWidth, maximumWidth) : 0
    implicitHeight: count > 0 ? chosenSize : 0

    orientation: ListView.Horizontal
    boundsBehavior: Flickable.StopAtBounds
    clip: true
    activeFocusOnTab: true
    // The current item follows the chosen account, not the other way around
    keyNavigationEnabled: false
    model: users

    function showCurrent() {
        positionViewAtIndex(currentUser, ListView.Contain);
    }

    onCurrentUserChanged: showCurrent()

    Keys.onLeftPressed: list.step(-1)
    Keys.onRightPressed: list.step(1)
    Keys.onReturnPressed: list.confirmed()
    Keys.onEnterPressed: list.confirmed()

    Accessible.role: Accessible.List
    Accessible.name: qsTr("Users")

    delegate: Item {
        id: cell

        required property var modelData
        readonly property bool current: modelData.userName === list.currentUserName

        width: current ? list.chosenWidth : list.otherWidth
        height: list.chosenSize

        // It only has its final place once it has grown
        onWidthChanged: {
            if (current)
                Qt.callLater(list.showCurrent);
        }

        Behavior on width {
            NumberAnimation {
                duration: 150
                easing.type: Easing.InOutQuad
            }
        }

        Accessible.role: Accessible.ListItem
        Accessible.name: modelData.displayName
        Accessible.selected: current
        Accessible.onPressAction: list.picked(modelData.userName, true)

        ProfilePicture {
            id: picture

            anchors.centerIn: parent
            width: cell.current ? list.chosenSize : list.otherSize
            height: width
            opacity: cell.current || hover.hovered ? 1 : 0.6

            source: cell.modelData.iconSource
            name: cell.modelData.displayName

            Behavior on width {
                NumberAnimation {
                    duration: 150
                    easing.type: Easing.InOutQuad
                }
            }
        }

        // Which one is chosen, and whether the arrow keys move it. It is drawn
        // over the edge, to leave the picture as large as the list is high.
        Rectangle {
            anchors.fill: picture

            radius: width / 2
            color: "transparent"
            border.width: 3
            border.color: list.activeFocus ? MD.Tokens.palette.primary80 : Qt.rgba(1, 1, 1, 0.75)
            visible: cell.current && (list.count > 1 || list.activeFocus)
        }

        HoverHandler {
            id: hover

            cursorShape: Qt.PointingHandCursor
        }

        TapHandler {
            onTapped: list.picked(cell.modelData.userName, true)
        }
    }
}
