// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import Liri.Settei
import io.liri.Fluo.Settings

ModulePage {
    title: qsTr("Dock")

    Settings {
        id: settings

        schema: "io.liri.fluo.shelf"
    }

    SettingsGroup {
        width: parent.width

        ComboRow {
            text: qsTr("Position")
            value: settings.location
            options: [
                {
                    value: 1,
                    text: qsTr("Bottom")
                },
                {
                    value: 0,
                    text: qsTr("Top")
                },
                {
                    value: 2,
                    text: qsTr("Left")
                },
                {
                    value: 3,
                    text: qsTr("Right")
                }
            ]
            onChosen: value => settings.location = value
        }

        ComboRow {
            text: qsTr("Size")
            value: settings.size
            options: [
                {
                    value: 0,
                    text: qsTr("Small")
                },
                {
                    value: 1,
                    text: qsTr("Medium")
                },
                {
                    value: 2,
                    text: qsTr("Large")
                }
            ]
            onChosen: value => settings.size = value
        }
    }

    SettingsGroup {
        width: parent.width
        title: qsTr("Behavior")

        SwitchRow {
            text: qsTr("Hide automatically")
            supportingText: qsTr("Make room for windows")
            checked: settings.hidePolicy === 1
            onSwitched: value => settings.hidePolicy = value ? 1 : 0
        }
    }
}
