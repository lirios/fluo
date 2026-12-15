// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

pragma ComponentBehavior: Bound

import QtQuick
import Fluid as MD
import Liri.Settei
import io.liri.Fluo.Settings

ModulePage {
    id: page

    // The layouts that match what is typed, without those in use
    readonly property var matches: {
        const wanted = search.text.trim().toLowerCase();
        if (!wanted)
            return [];
        return SettingsApp.keyboardLayouts.filter(code => !settings.layouts.includes(code) && (code.startsWith(wanted) || SettingsApp.keyboardLayoutName(code).toLowerCase().includes(wanted))).slice(0, 8);
    }

    // One variant for each layout, in the same order
    function variants(): var {
        return settings.layouts.map((layout, index) => settings.variants[index] ?? "");
    }

    function addLayout(code: string) {
        const variants = page.variants();
        settings.variants = variants.concat([""]);
        settings.layouts = Array.from(settings.layouts).concat([code]);
        search.text = "";
    }

    function removeLayout(index: int) {
        const variants = page.variants();
        variants.splice(index, 1);
        const layouts = Array.from(settings.layouts);
        layouts.splice(index, 1);
        settings.variants = variants;
        settings.layouts = layouts;
    }

    title: qsTr("Keyboard")

    Settings {
        id: settings

        schema: "io.liri.fluo.peripherals.keyboard"
    }

    SettingsGroup {
        width: parent.width
        title: qsTr("Layouts")

        InfoRow {
            visible: settings.layouts.length === 0
            text: qsTr("System default")
        }

        Repeater {
            model: settings.layouts

            delegate: InfoRow {
                id: layout

                required property string modelData
                required property int index

                text: SettingsApp.keyboardLayoutName(modelData)
                supportingText: settings.variants[index] ? modelData + " (" + settings.variants[index] + ")" : modelData
                trailing: MD.IconButton {
                    type: MD.IconButton.Type.Standard
                    icon.name: MD.Symbols.deleteIcon
                    text: qsTr("Remove %1").arg(layout.text)
                    onClicked: page.removeLayout(layout.index)
                }
            }
        }
    }

    SettingsGroup {
        width: parent.width
        title: qsTr("Add a layout")
        visible: SettingsApp.keyboardLayouts.length > 0

        MD.TextField {
            id: search

            width: parent.width
            label: qsTr("Search by language or code")
        }

        Repeater {
            model: page.matches

            delegate: MD.ListItem {
                required property string modelData

                width: parent?.width ?? 0
                segmented: true
                text: SettingsApp.keyboardLayoutName(modelData)
                supportingText: modelData
                onClicked: page.addLayout(modelData)
            }
        }
    }

    SettingsGroup {
        width: parent.width
        title: qsTr("Key repeat")

        SwitchRow {
            text: qsTr("Repeat keys")
            supportingText: qsTr("A key held down repeats")
            checked: settings.repeat
            onSwitched: value => settings.repeat = value
        }

        SliderRow {
            visible: settings.repeat
            text: qsTr("Repeats per second")
            from: 1
            to: 100
            stepSize: 1
            value: settings.repeatRate
            onMoved: value => settings.repeatRate = Math.round(value)
        }

        SliderRow {
            visible: settings.repeat
            text: qsTr("Delay before repeating")
            from: 100
            to: 2000
            stepSize: 50
            value: settings.repeatDelay
            format: value => qsTr("%1 ms").arg(Math.round(value))
            onMoved: value => settings.repeatDelay = Math.round(value)
        }
    }
}
