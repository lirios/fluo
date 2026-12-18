// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import Quickshell
import Fluid as MD
import Fluo.Services.Computer

import qs.Modules.Power

DetailPage {
    id: page

    signal closeRequested

    // Asks first, and runs the action when the time to answer is up
    function confirm(action: var) {
        // Read before closing, which destroys the page
        const screen = page.QsWindow.window.screen;
        closeRequested();
        PowerState.request(action, screen);
    }

    title: qsTr("Power")

    DeviceRow {
        text: qsTr("Suspend")
        iconName: MD.Symbols.bedtime
        visible: Computer.canSuspend
        onClicked: {
            page.closeRequested();
            Computer.suspend();
        }
    }

    DeviceRow {
        text: qsTr("Restart…")
        iconName: MD.Symbols.restartAlt
        visible: Computer.canReboot
        onClicked: page.confirm(PowerActions.restart)
    }

    DeviceRow {
        text: qsTr("Shut down…")
        iconName: MD.Symbols.powerSettingsNew
        visible: Computer.canPowerOff
        onClicked: page.confirm(PowerActions.shutDown)
    }

    DeviceRow {
        text: qsTr("Log out…")
        iconName: MD.Symbols.logout
        visible: SessionActions.canLogout
        onClicked: page.confirm(SessionActions.logOut)
    }
}
