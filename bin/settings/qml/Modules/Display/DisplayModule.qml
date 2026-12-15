// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import Fluo.Services.Brightness
import io.liri.Fluo.Settings

ModulePage {
    title: qsTr("Display")

    // The kernel does not tell about changes made by others
    Component.onCompleted: Brightness.refresh()

    SettingsGroup {
        width: parent.width
        title: qsTr("Brightness")

        SliderRow {
            visible: Brightness.available
            text: qsTr("Screen brightness")
            value: Brightness.value
            format: value => Math.round(value * 100) + "%"
            onMoved: value => Brightness.value = value
        }

        InfoRow {
            visible: !Brightness.available
            text: qsTr("Not available")
            supportingText: qsTr("This device has no adjustable backlight")
        }
    }
}
