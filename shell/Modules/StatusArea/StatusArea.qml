// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Layouts
import Quickshell
import Quickshell.Services.SystemTray
import Fluid as MD

import qs.Modules.Notifications
import qs.Modules.StatusArea.Indicators
import qs.Modules.QuickSettings
import qs.Theme

// Right end of the shelf: tray icons, then one pill each for notifications,
// calendar and quick settings
RowLayout {
    id: root

    // Height of the screen area above the shelf, which popups must fit in
    required property real availableHeight

    spacing: MD.Tokens.measurement.space50

    SystemClock {
        id: clock

        precision: SystemClock.Minutes
    }

    // Tray icons
    Repeater {
        model: SystemTray.items

        delegate: TrayIndicator {
            Layout.rightMargin: MD.Tokens.measurement.space50
        }
    }

    // Notifications, shown only when there is something to tell
    StatusPill {
        id: notificationsPill

        visible: NotificationState.count > 0 || NotificationState.doNotDisturb || notificationCenter.visible
        open: notificationCenter.visible
        Accessible.name: qsTr("%n notification(s)", "", NotificationState.count)

        onClicked: notificationCenter.visible = !notificationCenter.visible

        contentItem: Item {
            implicitWidth: indicator.implicitWidth
            implicitHeight: indicator.implicitHeight

            NotificationsIndicator {
                id: indicator

                anchors.centerIn: parent
                color: notificationsPill.contentColor
            }
        }

        NotificationCenter {
            id: notificationCenter

            anchor.item: notificationsPill
            availableHeight: root.availableHeight
        }
    }

    // Date
    StatusPill {
        id: datePill

        open: calendar.visible
        Accessible.name: clock.date.toLocaleDateString(Qt.locale(), Locale.LongFormat)

        onClicked: calendar.visible = !calendar.visible

        contentItem: DateIndicator {
            date: clock.date
            color: datePill.contentColor
        }

        CalendarPopup {
            id: calendar

            anchor.item: datePill
            today: clock.date
        }
    }

    // Quick settings
    StatusPill {
        id: statusPill

        open: quickSettings.visible
        Accessible.name: qsTr("Quick settings, %1, %2").arg(userIndicator.displayName).arg(Qt.formatDateTime(clock.date, "HH:mm"))

        onClicked: quickSettings.visible = !quickSettings.visible

        contentItem: Row {
            spacing: MD.Tokens.measurement.space100

            AudioIndicator {
                anchors.verticalCenter: parent.verticalCenter
                color: statusPill.contentColor
            }

            NetworkIndicator {
                anchors.verticalCenter: parent.verticalCenter
                color: statusPill.contentColor
            }

            BluetoothIndicator {
                anchors.verticalCenter: parent.verticalCenter
                color: statusPill.contentColor
            }

            BatteryIndicator {
                anchors.verticalCenter: parent.verticalCenter
                color: statusPill.contentColor
            }

            ClockIndicator {
                anchors.verticalCenter: parent.verticalCenter
                date: clock.date
                color: statusPill.contentColor
            }

            UserIndicator {
                id: userIndicator

                anchors.verticalCenter: parent.verticalCenter
            }
        }

        QuickSettings {
            id: quickSettings

            anchor.item: statusPill
        }
    }
}
