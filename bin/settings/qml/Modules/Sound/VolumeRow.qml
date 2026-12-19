// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Layouts
import Fluid as MD
import Fluo.Services.Audio

// The volume and mute of a device or of the stream of an application
MD.ListItem {
    id: row

    // The list and the row of it that the controls change
    property int kind
    required property int key
    required property real volume
    required property bool muted
    property bool hasVolume: true
    // The symbols of the mute button
    property string symbol: MD.Symbols.volumeUp
    property string mutedSymbol: MD.Symbols.volumeOff
    // What goes before the name
    property Component picture

    function percent(value: real): string {
        return Math.round(value * 100) + "%";
    }

    width: parent?.width ?? 0
    segmented: true
    // The controls take the input, not the row
    focusPolicy: Qt.NoFocus
    hoverEnabled: false

    contentItem: ColumnLayout {
        spacing: 4

        RowLayout {
            spacing: 12

            Loader {
                sourceComponent: row.picture
            }

            ColumnLayout {
                spacing: 0

                MD.Label {
                    Layout.fillWidth: true
                    text: row.text
                    textFormat: Text.PlainText
                    typescale: MD.Tokens.typescale.bodyLarge
                    color: MD.Style.onSurfaceColor
                    elide: Text.ElideRight
                }

                MD.Label {
                    Layout.fillWidth: true
                    visible: row.supportingText !== ""
                    text: row.supportingText
                    textFormat: Text.PlainText
                    typescale: MD.Tokens.typescale.bodyMedium
                    color: MD.Style.onSurfaceVariantColor
                    elide: Text.ElideRight
                }
            }
        }

        RowLayout {
            spacing: 8

            MD.IconButton {
                type: MD.IconButton.Type.Standard
                text: row.muted ? qsTr("Unmute %1").arg(row.text) : qsTr("Mute %1").arg(row.text)
                icon.name: row.muted ? row.mutedSymbol : row.symbol
                onClicked: Audio.setMuted(row.kind, row.key, !row.muted)
            }

            MD.Slider {
                id: slider

                Layout.fillWidth: true
                visible: row.hasVolume
                from: 0
                to: 1.5
                stepSize: 0.05
                tickVisibilityMode: MD.Slider.TickVisibilityMode.Hidden
                valueIndicatorText: row.percent(value)
                Accessible.name: qsTr("Volume of %1").arg(row.text)
                onMoved: {
                    if (row.muted)
                        Audio.setMuted(row.kind, row.key, false);
                    Audio.setVolume(row.kind, row.key, value);
                }

                // What the server says would pull the handle from under the finger
                Binding on value {
                    value: row.volume
                    when: !slider.pressed
                    restoreMode: Binding.RestoreNone
                }
            }

            MD.Label {
                Layout.minimumWidth: 48
                visible: row.hasVolume
                text: row.percent(slider.pressed ? slider.value : row.volume)
                horizontalAlignment: Text.AlignRight
                typescale: MD.Tokens.typescale.labelLarge
                color: MD.Style.onSurfaceVariantColor
            }
        }
    }
}
