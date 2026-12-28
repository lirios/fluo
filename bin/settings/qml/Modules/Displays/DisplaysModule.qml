// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

pragma ComponentBehavior: Bound

import QtQuick
import Fluid as MD
import Fluo.ScreenLabels
import Fluo.Services.Brightness
import Fluo.Services.Screens
import io.liri.Fluo.Settings

ModulePage {
    id: page

    // The screen that the user picked, which may be gone by now
    property string picked
    readonly property string current: Screens.names.includes(picked) ? picked : Screens.names[0] ?? ""
    // What was applied last did not work
    property bool failed

    title: qsTr("Displays")
    errorMessage: failed ? qsTr("The displays do not work with these settings") : ""
    actions: [
        MD.AppBarAction {
            text: qsTr("Discard changes")
            icon.name: MD.Symbols.undo
            visible: Screens.available && Screens.changed
            enabled: !Screens.busy
            onTriggered: Screens.reset()
        }
    ]
    primaryAction: MD.AppBarAction {
        text: qsTr("Apply")
        icon.name: MD.Symbols.check
        visible: Screens.available && Screens.changed
        enabled: !Screens.busy
        onTriggered: Screens.apply()
    }

    // The kernel does not tell about changes made by others
    Component.onCompleted: Brightness.refresh()

    Connections {
        target: Screens

        function onDraftChanged() {
            page.failed = false;
        }

        function onApplyFailed() {
            page.failed = true;
        }
    }

    // The screens show their names while the user is here
    ScreenLabelsRequest {
        active: Application.state === Qt.ApplicationActive
    }

    ConfirmPopup {}

    SettingsGroup {
        width: parent.width
        visible: !Screens.available

        InfoRow {
            text: qsTr("Arrangement and resolution are not available")
            supportingText: qsTr("This desktop does not let applications set up the displays")
        }
    }

    Arrangement {
        width: parent.width
        visible: Screens.available && Screens.shownCount > 1
        current: page.current
        onSelected: name => page.picked = name
    }

    SettingsGroup {
        width: parent.width
        visible: Screens.available && Screens.screens.count > 1

        Repeater {
            model: Screens.screens

            ScreenRow {
                highlighted: name === page.current
                onClicked: page.picked = name
            }
        }
    }

    Repeater {
        model: Screens.screens

        ScreenSettings {
            width: parent?.width ?? 0
            visible: Screens.available && name === page.current
            enabled: !Screens.busy
        }
    }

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
