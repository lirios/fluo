// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import Quickshell
import Fluid as MD

import qs.Components

// Asks to confirm a power action before running it
ModalDialog {
    id: dialog

    // Seconds the user has to answer before the action runs by itself
    readonly property int timeout: 60

    property var action: null
    property int remaining: timeout

    function confirm() {
        // The dialog stays visible while fading out
        if (!dialog.opened)
            return;
        dialog.close();
        dialog.action.run();
    }

    title: action?.title ?? ""
    text: {
        if (!action)
            return "";
        const consequence = qsTr("Open applications will be closed and unsaved work will be lost.");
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
            text: dialog.action?.confirmText ?? ""
            onClicked: dialog.confirm()
        }
    ]

    Timer {
        interval: 1000
        repeat: true
        running: dialog.opened
        onTriggered: {
            dialog.remaining--;
            if (dialog.remaining <= 0)
                dialog.confirm();
        }
    }

    Connections {
        target: PowerState

        function onRequested(action: var, screen: ShellScreen) {
            // Leave the open dialog as it is
            if (dialog.opened)
                return;
            dialog.action = action;
            dialog.screen = screen;
            dialog.remaining = dialog.timeout;
            // Cancel has the focus, so that a stray key press does no harm
            if (dialog.open())
                Qt.callLater(() => cancelButton.forceActiveFocus(Qt.TabFocusReason));
        }
    }
}
