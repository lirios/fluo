// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import Quickshell
import Fluid as MD

import qs.Components

// Asks to confirm a power action before running it. While an application
// holds back the end of the session, it says which, and waits for the user.
ModalDialog {
    id: dialog

    // Seconds the user has to answer before the action runs by itself
    readonly property int timeout: 60

    property var action: null
    property int remaining: timeout
    readonly property var blockers: PowerState.logoutBlockers
    readonly property bool blocked: blockers.length > 0

    // What was asked for while another dialog was open, as {action, screen}
    property var waiting: null

    // Waits for its turn when another dialog is in the way, so that a logout
    // that was called off does not go unnoticed
    function show(action: var, screen: ShellScreen) {
        dialog.action = action;
        dialog.screen = screen;
        dialog.remaining = dialog.timeout;
        if (!dialog.open()) {
            dialog.waiting = {
                action: action,
                screen: screen
            };
            return;
        }
        dialog.waiting = null;
        // Cancel has the focus, so that a stray key press does no harm
        Qt.callLater(() => cancelButton.forceActiveFocus(Qt.TabFocusReason));
    }

    function showWaiting() {
        // A dialog that takes the place of a yielding one is open by now
        if (dialog.waiting && !ModalState.current)
            dialog.show(dialog.waiting.action, dialog.waiting.screen);
    }

    function confirm() {
        // The dialog stays visible while fading out
        if (!dialog.opened)
            return;
        const anyway = dialog.blocked;
        dialog.close();
        dialog.action.run(anyway);
    }

    // The countdown starts over once nothing is in the way
    onBlockedChanged: remaining = timeout

    title: action?.title ?? ""
    text: {
        if (!action)
            return "";
        const consequence = qsTr("Open applications will be closed and unsaved work will be lost.");
        if (blocked)
            return consequence;
        const countdown = remaining === 1 ? qsTr("%1 in 1 second.").arg(action.text) : qsTr("%1 in %2 seconds.").arg(action.text).arg(remaining);
        return countdown + " " + consequence;
    }

    actions: [
        MD.Button {
            id: cancelButton

            type: MD.Button.Text
            text: qsTr("Cancel")
            onClicked: dialog.close()
        },
        MD.Button {
            type: MD.Button.Text
            text: (dialog.blocked ? dialog.action?.anywayText : dialog.action?.confirmText) ?? ""
            onClicked: dialog.confirm()
        }
    ]

    Timer {
        interval: 1000
        repeat: true
        // Nothing runs by itself over an application's objection
        running: dialog.opened && !dialog.blocked
        onTriggered: {
            dialog.remaining--;
            if (dialog.remaining <= 0)
                dialog.confirm();
        }
    }

    BlockerList {
        title: qsTr("Applications in the way:")
        blockers: dialog.blockers
    }

    Connections {
        target: PowerState

        function onRequested(action: var, screen: ShellScreen) {
            // Leave the open dialog as it is
            if (!dialog.opened)
                dialog.show(action, screen);
        }
    }

    Connections {
        target: ModalState

        function onCurrentChanged() {
            Qt.callLater(dialog.showWaiting);
        }
    }
}
