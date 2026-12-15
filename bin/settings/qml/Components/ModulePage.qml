// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import Fluid as MD
import Fluo.Services.Polkit

// A module: its app bar and, scrolling below it, its groups of settings
Item {
    id: page

    property string title
    // Whether there is a list to go back to
    property bool showBack
    // What the settings of the module need authorization for, if anything:
    // they are locked until the user unlocks it
    property AuthorizedAction authorization
    readonly property bool needsAuthorization: authorization !== null
    readonly property bool unlocked: authorization === null || authorization.authorized
    default property alias content: column.data

    signal backRequested

    MD.AppBar {
        id: appBar

        anchors.top: parent.top
        anchors.left: parent.left
        anchors.right: parent.right
        title: page.title
        scrollTarget: flickable
        navigationAction: MD.AppBarAction {
            text: qsTr("Back")
            icon.name: MD.Symbols.arrowBack
            visible: page.showBack
            onTriggered: page.backRequested()
        }
        actions: [
            MD.AppBarAction {
                text: qsTr("Unlock")
                icon.name: MD.Symbols.lock
                visible: !page.unlocked
                enabled: !page.authorization?.busy
                onTriggered: page.authorization.authorize()
            }
        ]
    }

    Flickable {
        id: flickable

        anchors.top: appBar.bottom
        anchors.bottom: parent.bottom
        anchors.left: parent.left
        anchors.right: parent.right
        contentWidth: width
        contentHeight: column.height + 32
        boundsBehavior: Flickable.StopAtBounds
        clip: true

        Column {
            id: column

            x: (flickable.width - width) / 2
            y: 8
            width: Math.min(640, flickable.width - 32)
            spacing: 16

            LockBanner {
                authorization: page.authorization
                width: parent.width
            }
        }
    }
}
