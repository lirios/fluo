// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import QtQuick.Layouts
import Quickshell
import Fluid as MD
import Fluo.Compositor
import Fluo.Services.Computer
import Fluo.Session

import qs.Components

// The power choices that the power button shows, when it is set to ask. The
// compositor asks for it: it suspends instead when this does not show up.
ModalDialog {
    id: dialog

    // Hands over to the dialog that confirms what takes the computer down
    function confirm(action: var) {
        const screen = dialog.screen;
        dialog.close();
        PowerState.request(action, screen);
    }

    title: qsTr("Power")

    onOpenedChanged: {
        if (opened)
            Session.refreshSleepBlockers();
    }

    actions: [
        MD.Button {
            id: cancelButton

            type: MD.Button.Text
            text: qsTr("Cancel")
            onClicked: dialog.close()
            // Up to the last of the choices
            Keys.onUpPressed: cancelButton.nextItemInFocusChain(false).forceActiveFocus(Qt.BacktabFocusReason)
        }
    ]

    // The entries of the power page of Quick Settings, as menu items
    ColumnLayout {
        Layout.fillWidth: true
        spacing: 0

        PowerItem {
            text: qsTr("Suspend")
            icon.name: MD.Symbols.bedtime
            visible: Computer.canSuspend
            onTriggered: {
                dialog.close();
                Computer.suspend();
            }
        }

        PowerItem {
            text: qsTr("Restart…")
            icon.name: MD.Symbols.restartAlt
            visible: Computer.canReboot
            onTriggered: dialog.confirm(PowerActions.restart)
        }

        PowerItem {
            text: qsTr("Shut down…")
            icon.name: MD.Symbols.powerSettingsNew
            visible: Computer.canPowerOff
            onTriggered: dialog.confirm(PowerActions.shutDown)
        }

        PowerItem {
            text: qsTr("Log out…")
            icon.name: MD.Symbols.logout
            visible: SessionActions.canLogout
            onTriggered: dialog.confirm(SessionActions.logOut)
        }
    }

    BlockerList {
        title: qsTr("Keeping the computer awake:")
        blockers: Session.sleepBlockers
    }

    BlockerList {
        title: qsTr("Holding back logging out:")
        blockers: PowerState.logoutBlockers
    }

    BlockerList {
        title: qsTr("Holding back switching users:")
        blockers: PowerState.switchUserBlockers
    }

    // Outside a Menu, so the keys that move in one are handled here
    component PowerItem: MD.MenuItem {
        id: item

        Layout.fillWidth: true

        Keys.onUpPressed: item.nextItemInFocusChain(false).forceActiveFocus(Qt.BacktabFocusReason)
        Keys.onDownPressed: item.nextItemInFocusChain(true).forceActiveFocus(Qt.TabFocusReason)
        Keys.onReturnPressed: clicked()
        Keys.onEnterPressed: clicked()
    }

    Connections {
        target: Compositor

        function onPowerMenuRequested() {
            // Leave the open dialog as it is
            if (dialog.opened)
                return;
            // Cancel has the focus, so that a stray key press does no harm
            if (dialog.open())
                Qt.callLater(() => cancelButton.forceActiveFocus(Qt.TabFocusReason));
        }
    }
}
