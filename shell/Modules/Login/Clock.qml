// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import QtQuick.Layouts
import Fluid as MD

ColumnLayout {

    property date currentTime: new Date()

    spacing: MD.Tokens.measurement.space100

    Timer {
        interval: 1000
        running: true
        repeat: true
        onTriggered: currentTime = new Date()
    }

    MD.Label {
        Layout.alignment: Qt.AlignHCenter

        font.pixelSize: 100
        font.weight: Font.Thin
        text: Qt.formatTime(currentTime, "hh:mm")
        color: Qt.rgba(1, 1, 1, 0.75)
    }

    MD.Label {
        Layout.alignment: Qt.AlignHCenter

        font.pixelSize: 36
        font.weight: Font.Medium
        text: Qt.formatDate(currentTime, "dddd, MMMM d")
        color: Qt.rgba(1, 1, 1, 0.75)
    }
}
