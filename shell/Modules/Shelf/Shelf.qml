// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import Quickshell

PanelWindow {
    anchors {
        bottom: true
        left: true
        right: true
    }

    implicitHeight: 32

    Text {
        anchors.centerIn: parent
        text: qsTr("Fluo")
    }
}
