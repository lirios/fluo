// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Controls as QQC
import QtQuick.Layouts
import Fluid as MD

import qs.Theme

StatusPopup {
    id: popup

    required property date today

    // First day of the month shown
    property date shownMonth: new Date()

    function showMonth(offset: int) {
        shownMonth = new Date(shownMonth.getFullYear(), shownMonth.getMonth() + offset, 1);
    }

    function showToday() {
        shownMonth = new Date(today.getFullYear(), today.getMonth(), 1);
    }

    onVisibleChanged: {
        if (visible)
            showToday();
    }

    ColumnLayout {
        width: Theme.calendarWidth
        spacing: MD.Tokens.measurement.space100

        MD.Label {
            Layout.fillWidth: true
            typescale: MD.Tokens.typescale.titleLarge
            text: popup.today.toLocaleDateString(Qt.locale(), "dddd, d MMMM")
        }

        RowLayout {
            Layout.fillWidth: true

            MD.Label {
                Layout.fillWidth: true
                typescale: MD.Tokens.typescale.titleSmall
                text: popup.shownMonth.toLocaleDateString(Qt.locale(), "MMMM yyyy")
            }

            MD.Button {
                type: MD.Button.Text
                text: qsTr("Today")
                onClicked: popup.showToday()
            }

            MD.IconButton {
                type: MD.IconButton.Type.Standard
                text: qsTr("Previous month")
                icon.name: MD.Symbols.chevronLeft
                onClicked: popup.showMonth(-1)
            }

            MD.IconButton {
                type: MD.IconButton.Type.Standard
                text: qsTr("Next month")
                icon.name: MD.Symbols.chevronRight
                onClicked: popup.showMonth(1)
            }
        }

        QQC.DayOfWeekRow {
            Layout.fillWidth: true

            delegate: MD.Label {
                required property string narrowName

                typescale: MD.Tokens.typescale.labelMedium
                color: MD.Style.onSurfaceVariantColor
                text: narrowName
                horizontalAlignment: Text.AlignHCenter
            }
        }

        QQC.MonthGrid {
            id: grid

            Layout.fillWidth: true
            month: popup.shownMonth.getMonth()
            year: popup.shownMonth.getFullYear()

            delegate: Item {
                id: day

                required property var model

                readonly property bool isToday: model.day === popup.today.getDate() && model.month === popup.today.getMonth() && model.year === popup.today.getFullYear()

                implicitWidth: 40
                implicitHeight: 40

                Rectangle {
                    anchors.centerIn: parent
                    width: 36
                    height: 36
                    radius: 18
                    color: MD.Style.primaryColor
                    visible: day.isToday
                }

                MD.Label {
                    anchors.centerIn: parent
                    typescale: MD.Tokens.typescale.bodyMedium
                    text: day.model.day
                    color: day.isToday ? MD.Style.onPrimaryColor : MD.Style.onSurfaceColor
                    opacity: day.model.month === grid.month ? 1 : 0.38
                }
            }
        }
    }
}
