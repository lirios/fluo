// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import Fluo.Dialogs

import qs.Components

// A dialog that asks the user what the portal needs to know. It comes up by
// itself, so it gives way to the dialogs the user asked for, such as the power
// ones, and comes back after them.
ModalDialog {
    id: dialog

    // The request being asked, 0 when there is none
    property int ticket: 0

    // What gets the keyboard when the dialog shows up
    property Item initialFocus: null

    // Set shortly after showing up, so that a click or key press meant for
    // what was there before does nothing
    property bool armed: false

    function present() {
        if (!dialog.ticket || dialog.opened || ModalState.current)
            return;
        dialog.armed = false;
        if (dialog.open()) {
            armTimer.restart();
            Qt.callLater(() => dialog.initialFocus?.forceActiveFocus(Qt.TabFocusReason));
        }
    }

    // Takes the dialog down, and returns the ticket to answer, or 0 when there
    // is nothing to answer
    function finish(): int {
        const ticket = dialog.ticket;
        if (ticket) {
            // The dialog stays visible while fading out
            dialog.ticket = 0;
            dialog.close();
        }
        return ticket;
    }

    function refuse() {
        const ticket = dialog.finish();
        if (ticket)
            Dialogs.deny(ticket);
    }

    yields: true
    // A press outside is too easy to make by accident
    closePolicy: ClosePolicy.CloseOnEscape

    onDismissed: dialog.refuse()

    Timer {
        id: armTimer

        interval: 500
        onTriggered: dialog.armed = true
    }

    Connections {
        target: Dialogs

        function onRequestClosed(ticket: int) {
            if (ticket === dialog.ticket)
                dialog.finish();
        }
    }

    // Comes back once the dialog that took its place is closed
    Connections {
        target: ModalState

        function onCurrentChanged() {
            // Later, as one dialog may be handing over to another
            if (!ModalState.current)
                Qt.callLater(dialog.present);
        }
    }
}
