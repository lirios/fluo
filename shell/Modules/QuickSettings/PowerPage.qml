// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import Quickshell
import Fluid as MD
import Fluo.Services.Computer
import Fluo.Session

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

    Component.onCompleted: Session.refreshSleepBlockers()

    DeviceRow {
        text: qsTr("Suspend")
        iconName: MD.Symbols.bedtime
        visible: Computer.canSuspend
        // The user may suspend all the same
        supportingText: Session.sleepBlockers.length > 0 ? qsTr("Kept awake by %1").arg(PowerState.namesOf(Session.sleepBlockers)) : ""
        onClicked: {
            page.closeRequested();
            Computer.suspend();
        }
    }

    // Without Suspend, which a lock that holds back the user too takes away
    BlockerList {
        title: qsTr("Keeping the computer awake:")
        blockers: Computer.canSuspend ? [] : Session.sleepBlockers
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
        supportingText: PowerState.logoutBlockers.length > 0 ? qsTr("Held back by %1").arg(PowerState.namesOf(PowerState.logoutBlockers)) : ""
        onClicked: page.confirm(SessionActions.logOut)
    }
}
