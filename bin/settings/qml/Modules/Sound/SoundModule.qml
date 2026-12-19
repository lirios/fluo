// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

pragma ComponentBehavior: Bound

import QtQuick
import Fluid as MD
import Fluo.Services.Audio
import io.liri.Fluo.Settings

ModulePage {
    title: qsTr("Sound")

    SettingsGroup {
        width: parent.width
        visible: !Audio.available

        InfoRow {
            text: qsTr("Not available")
            supportingText: qsTr("No sound server is running")
        }
    }

    SettingsGroup {
        width: parent.width
        title: qsTr("Output")
        visible: Audio.available

        Repeater {
            model: Audio.outputs

            DeviceRow {
                kind: Audio.Output
                onChosen: name => Audio.setDefaultOutput(name)
            }
        }

        InfoRow {
            visible: Audio.outputs.count === 0
            text: qsTr("No output devices")
        }
    }

    SettingsGroup {
        width: parent.width
        title: qsTr("Input")
        visible: Audio.available

        Repeater {
            model: Audio.inputs

            DeviceRow {
                kind: Audio.Input
                symbol: MD.Symbols.mic
                mutedSymbol: MD.Symbols.micOff
                onChosen: name => Audio.setDefaultInput(name)
            }
        }

        InfoRow {
            visible: Audio.inputs.count === 0
            text: qsTr("No microphones")
        }
    }

    SettingsGroup {
        width: parent.width
        title: qsTr("Applications")
        visible: Audio.available

        Repeater {
            model: Audio.playback

            StreamRow {
                kind: Audio.Playback
            }
        }

        InfoRow {
            visible: Audio.playback.count === 0
            text: qsTr("No applications are playing sound")
        }
    }

    SettingsGroup {
        width: parent.width
        title: qsTr("Recording")
        visible: Audio.recording.count > 0

        Repeater {
            model: Audio.recording

            StreamRow {
                kind: Audio.Recording
                symbol: MD.Symbols.mic
                mutedSymbol: MD.Symbols.micOff
            }
        }
    }

    SettingsGroup {
        width: parent.width
        title: qsTr("Sound cards")
        visible: Audio.cards.count > 0

        Repeater {
            model: Audio.cards

            ComboRow {
                required property int key
                required property string description
                required property var profiles
                required property string activeProfile

                text: description
                // The names of profiles are long
                stacked: true
                value: Array.from(profiles).findIndex(profile => profile.name === activeProfile)
                options: Array.from(profiles, (profile, index) => ({
                            value: index,
                            text: profile.description
                        }))
                onChosen: value => Audio.setCardProfile(key, profiles[value].name)
            }
        }
    }
}
