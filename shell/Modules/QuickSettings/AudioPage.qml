// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Layouts
import Quickshell
import Quickshell.Services.Pipewire
import Fluid as MD

import qs.Modules.Shelf
import qs.Modules.StatusArea

// Choice of audio output and input
DetailPage {
    id: page

    readonly property var devices: Pipewire.nodes.values.filter(n => n.audio && !n.isStream)
    // The rest of the sound settings, if the settings application is installed
    readonly property var settings: DesktopEntries.applications.values.find(e => e.id === "io.liri.Fluo.Settings") ?? null
    // Told by its command: Quickshell 0.2.1 drops the first letter of action ids
    readonly property var soundAction: settings?.actions.find(a => a.command[a.command.length - 1] === "sound") ?? null

    signal closeRequested

    title: qsTr("Audio")

    MD.Label {
        Layout.leftMargin: MD.Tokens.measurement.space150
        typescale: MD.Tokens.typescale.titleSmall
        text: qsTr("Output")
    }

    Repeater {
        model: ScriptModel {
            values: page.devices.filter(n => n.isSink)
        }

        delegate: DeviceRow {
            required property var modelData

            text: modelData.description || modelData.name
            iconName: MD.Symbols.speaker
            current: modelData === SystemStatus.sink
            onClicked: Pipewire.preferredDefaultAudioSink = modelData
        }
    }

    MD.Label {
        Layout.leftMargin: MD.Tokens.measurement.space150
        Layout.topMargin: MD.Tokens.measurement.space150
        typescale: MD.Tokens.typescale.titleSmall
        text: qsTr("Input")
    }

    Repeater {
        model: ScriptModel {
            values: page.devices.filter(n => !n.isSink)
        }

        delegate: DeviceRow {
            required property var modelData

            text: modelData.description || modelData.name
            iconName: MD.Symbols.mic
            current: modelData === SystemStatus.source
            onClicked: Pipewire.preferredDefaultAudioSource = modelData
        }
    }

    MicrophoneSlider {
        Layout.fillWidth: true
    }

    MD.Button {
        Layout.alignment: Qt.AlignRight
        Layout.topMargin: MD.Tokens.measurement.space100
        type: MD.Button.Text
        text: qsTr("Sound settings")
        visible: page.soundAction !== null

        onClicked: {
            const application = page.settings;
            // fluo-session takes the id, and without it the command is run
            const action = {
                id: "sound",
                command: page.soundAction.command
            };
            page.closeRequested();
            AppStarter.start(application, action);
        }
    }
}
