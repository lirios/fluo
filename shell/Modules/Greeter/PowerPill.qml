// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Layouts
import Quickshell
import Fluid as MD
import Fluo.Services.Computer

import qs.Modules.Power
import qs.Modules.QuickSettings
import qs.Modules.StatusArea
import qs.Modules.StatusArea.Indicators
import qs.Theme

// The power pill, with a popup like the power page of the shell, less what
// needs somebody logged in. What takes the computer down is confirmed with the
// dialog of the shell.
StatusPill {
    id: pill

    // The popup was closed, so the keyboard can go back
    signal closed

    // Asks first, and runs the action when the time to answer is up
    function confirm(action: var) {
        PowerState.request(action, pill.QsWindow.window.screen);
    }

    visible: Computer.canSuspend || Computer.canReboot || Computer.canPowerOff
    open: popup.visible
    focusPolicy: Qt.TabFocus
    Accessible.name: qsTr("Power")

    onClicked: popup.visible = !popup.visible

    contentItem: Item {
        implicitWidth: indicator.implicitWidth
        implicitHeight: indicator.implicitHeight

        StatusIndicator {
            id: indicator

            anchors.centerIn: parent
            iconName: MD.Symbols.powerSettingsNew
            color: pill.contentColor
        }
    }

    StatusPopup {
        id: popup

        anchor.item: pill

        onVisibleChanged: {
            if (!visible)
                pill.closed();
        }

        ColumnLayout {
            width: Theme.quickSettingsWidth
            spacing: 0

            MD.Label {
                Layout.bottomMargin: MD.Tokens.measurement.space100

                typescale: MD.Tokens.typescale.titleMedium
                text: qsTr("Power")
            }

            DeviceRow {
                text: qsTr("Suspend")
                iconName: MD.Symbols.bedtime
                visible: Computer.canSuspend
                onClicked: {
                    popup.visible = false;
                    Computer.suspend();
                }
            }

            DeviceRow {
                text: qsTr("Restart…")
                iconName: MD.Symbols.restartAlt
                visible: Computer.canReboot
                onClicked: {
                    popup.visible = false;
                    pill.confirm(PowerActions.restart);
                }
            }

            DeviceRow {
                text: qsTr("Shut down…")
                iconName: MD.Symbols.powerSettingsNew
                visible: Computer.canPowerOff
                onClicked: {
                    popup.visible = false;
                    pill.confirm(PowerActions.shutDown);
                }
            }
        }
    }
}
