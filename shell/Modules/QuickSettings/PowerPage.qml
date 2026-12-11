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

    // Not set when the shell runs under another compositor
    readonly property string compositorPid: Quickshell.env("FLUO_COMPOSITOR_PID") ?? ""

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
        onClicked: page.confirm({
            title: qsTr("Restart?"),
            text: qsTr("The computer will restart"),
            confirmText: qsTr("Restart"),
            run: () => Computer.reboot()
        })
    }

    DeviceRow {
        text: qsTr("Shut down…")
        iconName: MD.Symbols.powerSettingsNew
        visible: Computer.canPowerOff
        onClicked: page.confirm({
            title: qsTr("Shut down?"),
            text: qsTr("The computer will shut down"),
            confirmText: qsTr("Shut down"),
            run: () => Computer.powerOff()
        })
    }

    DeviceRow {
        text: qsTr("Log out…")
        iconName: MD.Symbols.logout
        visible: Session.canLogout || page.compositorPid !== ""
        onClicked: page.confirm({
            title: qsTr("Log out?"),
            text: qsTr("You will be logged out"),
            confirmText: qsTr("Log out"),
            // Without fluo-session, ending the compositor ends the session. The
            // page is gone by the time this runs, so read the pid now.
            run: (pid => () => {
                        if (Session.canLogout)
                            Session.logout();
                        else
                            Quickshell.execDetached(["kill", "-TERM", pid]);
                    })(page.compositorPid)
        })
    }
}
