// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

pragma Singleton

import QtQuick
import Fluid as MD

// What the list shows of each module. The ids are also in src/modules.rs.
QtObject {
    readonly property list<string> groups: [qsTr("Personalization"), qsTr("Devices"), qsTr("System")]

    readonly property var modules: [
        {
            moduleId: "background",
            group: 0,
            title: qsTr("Background"),
            summary: qsTr("Wallpaper and colors"),
            symbol: MD.Symbols.wallpaper,
            source: Qt.resolvedUrl("Modules/Background/BackgroundModule.qml")
        },
        {
            moduleId: "dock",
            group: 0,
            title: qsTr("Dock"),
            summary: qsTr("Position, size and hiding"),
            symbol: MD.Symbols.dockToBottom,
            source: Qt.resolvedUrl("Modules/Dock/DockModule.qml")
        },
        {
            moduleId: "locale",
            group: 0,
            title: qsTr("Region & Language"),
            summary: qsTr("Language and formats"),
            symbol: MD.Symbols.language,
            source: Qt.resolvedUrl("Modules/Locale/LocaleModule.qml")
        },
        {
            moduleId: "displays",
            group: 1,
            title: qsTr("Displays"),
            summary: qsTr("Resolution and brightness"),
            symbol: MD.Symbols.monitor,
            source: Qt.resolvedUrl("Modules/Displays/DisplaysModule.qml")
        },
        {
            moduleId: "sound",
            group: 1,
            title: qsTr("Sound"),
            summary: qsTr("Volume and devices"),
            symbol: MD.Symbols.volumeUp,
            source: Qt.resolvedUrl("Modules/Sound/SoundModule.qml")
        },
        {
            moduleId: "keyboard",
            group: 1,
            title: qsTr("Keyboard"),
            summary: qsTr("Layouts and key repeat"),
            symbol: MD.Symbols.keyboard,
            source: Qt.resolvedUrl("Modules/Keyboard/KeyboardModule.qml")
        },
        {
            moduleId: "pointer",
            group: 1,
            title: qsTr("Mouse and touchpad"),
            summary: qsTr("Speed, scrolling and tapping"),
            symbol: MD.Symbols.mouse,
            source: Qt.resolvedUrl("Modules/Pointer/PointerModule.qml")
        },
        {
            moduleId: "power",
            group: 2,
            title: qsTr("Power"),
            summary: qsTr("Idling, power button and lid"),
            symbol: MD.Symbols.powerSettingsNew,
            source: Qt.resolvedUrl("Modules/Power/PowerModule.qml")
        },
        {
            moduleId: "users",
            group: 2,
            title: qsTr("Users"),
            summary: qsTr("Accounts and passwords"),
            symbol: MD.Symbols.person,
            source: Qt.resolvedUrl("Modules/Users/UsersModule.qml")
        },
        {
            moduleId: "about",
            group: 2,
            title: qsTr("About"),
            summary: qsTr("This device"),
            symbol: MD.Symbols.info,
            source: Qt.resolvedUrl("Modules/About/AboutModule.qml")
        }
    ]

    function find(moduleId: string): var {
        return modules.find(entry => entry.moduleId === moduleId) ?? null;
    }
}
