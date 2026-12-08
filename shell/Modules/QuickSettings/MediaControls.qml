// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import QtQuick.Layouts
import Quickshell.Services.Mpris
import Fluid as MD

// Controls of the media player that is playing, or else of the first one
Rectangle {
    id: root

    readonly property var player: Mpris.players.values.find(p => p.isPlaying) ?? Mpris.players.values[0] ?? null

    visible: player !== null
    implicitHeight: 64
    radius: MD.Tokens.measurement.space200
    color: MD.Style.surfaceContainerHighestColor

    RowLayout {
        anchors.fill: parent
        anchors.leftMargin: MD.Tokens.measurement.space200
        anchors.rightMargin: MD.Tokens.measurement.space100
        spacing: 0

        ColumnLayout {
            Layout.fillWidth: true
            spacing: 0

            MD.Label {
                Layout.fillWidth: true
                typescale: MD.Tokens.typescale.labelLarge
                text: root.player?.trackTitle || root.player?.identity || ""
                textFormat: Text.PlainText
                elide: Text.ElideRight
            }

            MD.Label {
                Layout.fillWidth: true
                typescale: MD.Tokens.typescale.bodySmall
                color: MD.Style.onSurfaceVariantColor
                text: root.player?.trackArtist ?? ""
                textFormat: Text.PlainText
                elide: Text.ElideRight
                visible: text !== ""
            }
        }

        MD.IconButton {
            type: MD.IconButton.Type.Standard
            text: qsTr("Previous")
            icon.name: MD.Symbols.skipPrevious
            enabled: root.player?.canGoPrevious ?? false
            onClicked: root.player.previous()
        }

        MD.IconButton {
            type: MD.IconButton.Type.Standard
            text: root.player?.isPlaying ? qsTr("Pause") : qsTr("Play")
            icon.name: root.player?.isPlaying ? MD.Symbols.pause : MD.Symbols.playArrow
            enabled: root.player?.canTogglePlaying ?? false
            onClicked: root.player.togglePlaying()
        }

        MD.IconButton {
            type: MD.IconButton.Type.Standard
            text: qsTr("Next")
            icon.name: MD.Symbols.skipNext
            enabled: root.player?.canGoNext ?? false
            onClicked: root.player.next()
        }
    }
}
