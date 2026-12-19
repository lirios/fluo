// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Layouts
import Fluid as MD
import Fluo.Services.Computer

import qs.Modules.StatusArea

DetailPage {
    id: page

    title: qsTr("Power mode")

    MD.Label {
        Layout.fillWidth: true
        Layout.leftMargin: MD.Tokens.measurement.space150
        Layout.rightMargin: MD.Tokens.measurement.space150
        visible: Computer.performanceDegraded !== ""
        typescale: MD.Tokens.typescale.bodySmall
        color: MD.Style.onSurfaceVariantColor
        wrapMode: Text.WordWrap
        text: visible ? SystemStatus.degradedText(Computer.performanceDegraded) : ""
    }

    Repeater {
        model: Computer.powerProfiles

        DeviceRow {
            required property string modelData

            text: SystemStatus.profileName(modelData)
            iconName: SystemStatus.profileIcon(modelData)
            current: Computer.powerProfile === modelData
            onClicked: {
                Computer.powerProfile = modelData;
                page.back();
            }
        }
    }
}
