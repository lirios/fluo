// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Layouts
import Quickshell
import Quickshell.Services.Pipewire
import Fluid as MD

import qs.Modules.StatusArea

// Choice of audio output and input
DetailPage {
    id: page

    readonly property var devices: Pipewire.nodes.values.filter(n => n.audio && !n.isStream)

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
}
