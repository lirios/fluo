// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

pragma ComponentBehavior: Bound

import QtQuick
import Fluo.Services.Brightness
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

    function profileName(profile: string): string {
        switch (profile) {
        case "power-saver":
            return qsTr("Power saver");
        case "balanced":
            return qsTr("Balanced");
        case "performance":
            return qsTr("Performance");
        }
        return profile;
    }

    function degradedReason(reason: string): string {
        switch (reason) {
        case "lap-detected":
            return qsTr("The computer is on your lap");
        case "high-operating-temperature":
            return qsTr("The computer is too hot");
        }
        return reason;
    }

    function deviceKind(kind: string): string {
        switch (kind) {
        case "battery":
            return qsTr("Battery");
        case "ups":
            return qsTr("UPS");
        case "mouse":
            return qsTr("Mouse");
        case "keyboard":
            return qsTr("Keyboard");
        case "touchpad":
            return qsTr("Touchpad");
        case "pen":
            return qsTr("Pen");
        case "gaming-input":
            return qsTr("Game controller");
        case "headset":
            return qsTr("Headset");
        case "headphones":
            return qsTr("Headphones");
        case "speakers":
            return qsTr("Speakers");
        case "phone":
            return qsTr("Phone");
        case "tablet":
            return qsTr("Tablet");
        }
        return qsTr("Device");
    }

    // The computer's own battery needs no model name
    function batteryName(battery: var): string {
        return battery.kind === "battery" || battery.name === "" ? deviceKind(battery.kind) : battery.name;
    }

    // Charge and what it is doing
    function batteryStatus(battery: var): string {
        const parts = [];
        if (battery.percentage >= 0)
            parts.push(battery.percentage + "%");
        else if (battery.level === "critical")
            parts.push(qsTr("Critically low"));
        else if (battery.level === "low")
            parts.push(qsTr("Low"));
        else if (battery.level === "normal")
            parts.push(qsTr("Normal"));
        else if (battery.level === "high")
            parts.push(qsTr("High"));
        else if (battery.level === "full")
            parts.push(qsTr("Full"));

        if (battery.state === "charging")
            parts.push(qsTr("Charging"));
        else if (battery.state === "discharging")
            parts.push(qsTr("Discharging"));
        else if (battery.state === "full" && battery.level !== "full")
            parts.push(qsTr("Fully charged"));
        else if (battery.state === "empty")
            parts.push(qsTr("Empty"));
        else if (battery.state === "not-charging")
            parts.push(qsTr("Not charging"));
        return parts.join(" · ");
    }

    title: qsTr("Power")

    Settings {
        id: settings

        schema: "io.liri.fluo.power"
    }

    SettingsGroup {
        width: parent.width
        title: qsTr("When idle")

        SwitchRow {
            visible: Brightness.available
            text: qsTr("Dim the screen before turning it off")
            checked: settings.idleDim
            onSwitched: value => settings.idleDim = value
        }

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

    SettingsGroup {
        width: parent.width
        title: qsTr("Power mode")
        visible: Computer.powerProfilesAvailable

        ComboRow {
            text: qsTr("Profile")
            value: Computer.powerProfiles.indexOf(Computer.powerProfile)
            options: Array.from(Computer.powerProfiles, (profile, index) => ({
                        value: index,
                        text: page.profileName(profile)
                    }))
            onChosen: value => Computer.powerProfile = Computer.powerProfiles[value]
        }

        InfoRow {
            visible: Computer.performanceDegraded !== ""
            text: qsTr("Performance is reduced")
            supportingText: page.degradedReason(Computer.performanceDegraded)
        }
    }

    SettingsGroup {
        width: parent.width
        title: qsTr("Batteries")
        visible: Computer.batteries.length > 0

        Repeater {
            model: Computer.batteries

            InfoRow {
                required property var modelData

                text: page.batteryName(modelData)
                supportingText: page.batteryStatus(modelData)
            }
        }
    }
}
