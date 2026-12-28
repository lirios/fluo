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
    // What else can be done in the app bar
    property list<MD.AppBarAction> actions
    // What the page is for at the moment, if anything: it floats over the
    // settings while it is visible
    property MD.AppBarAction primaryAction
    // Why the last request failed, which stays in sight below the title
    property string errorMessage

    readonly property MD.AppBarAction unlockAction: MD.AppBarAction {
        text: qsTr("Unlock")
        icon.name: MD.Symbols.lock
        visible: !page.unlocked
        enabled: !page.authorization?.busy
        onTriggered: page.authorization.authorize()
    }

    signal backRequested

    MD.AppBar {
        id: appBar

        anchors.top: parent.top
        anchors.left: parent.left
        anchors.right: parent.right
        title: page.title
        subtitle: page.errorMessage
        subtitleColor: MD.Style.errorColor
        scrollTarget: flickable
        navigationAction: MD.AppBarAction {
            text: qsTr("Back")
            icon.name: MD.Symbols.arrowBack
            visible: page.showBack
            onTriggered: page.backRequested()
        }
        actions: [page.unlockAction, ...page.actions]
    }

    Flickable {
        id: flickable

        anchors.top: appBar.bottom
        anchors.bottom: parent.bottom
        anchors.left: parent.left
        anchors.right: parent.right
        contentWidth: width
        // The last setting can be scrolled out from under the button
        contentHeight: column.height + 32 + (primaryButton.shown ? primaryButton.height + 16 : 0)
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

    MD.FAB {
        id: primaryButton

        readonly property bool shown: page.primaryAction?.visible ?? false

        anchors.right: parent.right
        anchors.bottom: parent.bottom
        anchors.margins: 16
        action: page.primaryAction
        visible: opacity > 0
        opacity: shown ? 1 : 0
        scale: shown ? 1 : 0.6

        Behavior on opacity {
            NumberAnimation {
                duration: MD.Tokens.motion.animation.expressiveFastEffects.duration
                easing.type: Easing.BezierSpline
                easing.bezierCurve: MD.Tokens.motion.animation.expressiveFastEffects.bezierCurve
            }
        }

        Behavior on scale {
            NumberAnimation {
                duration: MD.Tokens.motion.animation.expressiveFastSpatial.duration
                easing.type: Easing.BezierSpline
                easing.bezierCurve: MD.Tokens.motion.animation.expressiveFastSpatial.bezierCurve
            }
        }
    }
}
