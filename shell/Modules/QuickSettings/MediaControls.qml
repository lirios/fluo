// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import QtQuick.Layouts
import Quickshell.Widgets
import Fluid as MD

import qs.Components
import qs.Modules.Media

// Controls of the active media player, and the choice of it when there are more
Rectangle {
    id: root

    readonly property var player: ActivePlayer.player

    visible: player !== null
    implicitHeight: content.implicitHeight
    radius: MD.Tokens.measurement.space200
    color: MD.Style.surfaceContainerHighestColor

    ColumnLayout {
        id: content

        anchors.left: parent.left
        anchors.right: parent.right
        spacing: 0

        RowLayout {
            Layout.fillWidth: true
            Layout.preferredHeight: 72
            Layout.leftMargin: MD.Tokens.measurement.space150
            Layout.rightMargin: MD.Tokens.measurement.space100
            spacing: 0

            // Album art, or a note when there is none
            ClippingRectangle {
                Layout.preferredWidth: 48
                Layout.preferredHeight: 48
                Layout.rightMargin: MD.Tokens.measurement.space150
                radius: MD.Tokens.measurement.space150
                color: MD.Style.secondaryContainerColor

                MD.Symbol {
                    anchors.centerIn: parent
                    name: MD.Symbols.musicNote
                    color: MD.Style.onSecondaryContainerColor
                    visible: art.status !== Image.Ready
                }

                Image {
                    id: art

                    anchors.fill: parent
                    source: root.player?.trackArtUrl ?? ""
                    sourceSize.width: width * Screen.devicePixelRatio
                    sourceSize.height: height * Screen.devicePixelRatio
                    fillMode: Image.PreserveAspectCrop
                    asynchronous: true
                    visible: status === Image.Ready
                }
            }

            ColumnLayout {
                Layout.fillWidth: true
                spacing: 0

                MD.Label {
                    Layout.fillWidth: true
                    typescale: MD.Tokens.typescale.labelLarge
                    text: root.player?.trackTitle || root.player?.identity || ""
                    textFormat: Text.PlainText
                    wrapMode: Text.NoWrap
                    elide: Text.ElideRight
                }

                MD.Label {
                    Layout.fillWidth: true
                    typescale: MD.Tokens.typescale.bodySmall
                    color: MD.Style.onSurfaceVariantColor
                    // The application, when the track does not say who it is by
                    text: root.player?.trackArtist || (root.player?.trackTitle ? root.player.identity : "")
                    textFormat: Text.PlainText
                    wrapMode: Text.NoWrap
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

        PageIndicator {
            Layout.alignment: Qt.AlignHCenter
            Layout.bottomMargin: MD.Tokens.measurement.space50
            visible: count > 1
            interactive: true
            count: ActivePlayer.players.length
            currentIndex: ActivePlayer.index
            Accessible.name: qsTr("Media player")
            onCurrentIndexChanged: {
                if (currentIndex !== ActivePlayer.index)
                    ActivePlayer.select(currentIndex);
            }
        }
    }
}
