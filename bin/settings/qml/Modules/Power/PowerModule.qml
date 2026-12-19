// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import Fluo.Services.Computer
import Liri.Settei
import io.liri.Fluo.Settings

ModulePage {
    id: page

    // Values of io.liri.fluo.LidCloseAction
    readonly property var lidActions: [
        {
            value: 0,
            text: qsTr("Suspend")
        },
        {
            value: 1,
            text: qsTr("Hibernate")
        },
        {
            value: 2,
            text: qsTr("Lock the screen")
        },
        {
            value: 3,
            text: qsTr("Do nothing")
        }
    ]

    // Seconds of the idle delays, and the choice of never
    readonly property var idleDelays: [60, 120, 300, 600, 900, 1800, 3600].map(seconds => ({
                value: seconds,
                text: qsTr("%n minute(s)", "", seconds / 60)
            })).concat([
        {
            value: 0,
            text: qsTr("Never")
        }
    ])

    title: qsTr("Power")

    Settings {
        id: settings

        schema: "io.liri.fluo.power"
    }

    SettingsGroup {
        width: parent.width
        title: qsTr("When idle")

        ComboRow {
            text: qsTr("Turn the screen off after")
            value: settings.idleBlankDelay
            options: page.idleDelays
            onChosen: value => settings.idleBlankDelay = value
        }

        ComboRow {
            text: qsTr("Lock the screen after")
            value: settings.idleLockDelay
            options: page.idleDelays
            onChosen: value => settings.idleLockDelay = value
        }

        ComboRow {
            text: qsTr("Suspend on battery after")
            value: settings.idleSuspendDelay
            options: page.idleDelays
            onChosen: value => settings.idleSuspendDelay = value
        }

        ComboRow {
            text: qsTr("Suspend while plugged in after")
            value: settings.idleSuspendDelayOnAc
            options: page.idleDelays
            onChosen: value => settings.idleSuspendDelayOnAc = value
        }
    }

    SettingsGroup {
        width: parent.width
        title: qsTr("Power button")

        ComboRow {
            text: qsTr("When pressed")
            value: settings.powerButtonAction
            options: [
                {
                    value: 0,
                    text: qsTr("Ask what to do")
                },
                {
                    value: 1,
                    text: qsTr("Suspend")
                },
                {
                    value: 2,
                    text: qsTr("Hibernate")
                },
                {
                    value: 3,
                    text: qsTr("Power off")
                },
                {
                    value: 4,
                    text: qsTr("Do nothing")
                }
            ]
            onChosen: value => settings.powerButtonAction = value
        }

        ComboRow {
            text: qsTr("When held")
            value: settings.powerButtonLongPressAction
            options: [
                {
                    value: 0,
                    text: qsTr("Do nothing")
                },
                {
                    value: 1,
                    text: qsTr("Suspend")
                },
                {
                    value: 2,
                    text: qsTr("Hibernate")
                },
                {
                    value: 3,
                    text: qsTr("Power off")
                }
            ]
            onChosen: value => settings.powerButtonLongPressAction = value
        }
    }

    SettingsGroup {
        width: parent.width
        title: qsTr("Closing the lid")
        visible: Computer.lidPresent

        ComboRow {
            text: qsTr("On battery")
            value: settings.lidCloseAction
            options: page.lidActions
            onChosen: value => settings.lidCloseAction = value
        }

        ComboRow {
            text: qsTr("While plugged in")
            value: settings.lidCloseActionOnAc
            options: page.lidActions
            onChosen: value => settings.lidCloseActionOnAc = value
        }
    }
}
