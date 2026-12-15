// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Templates as T
import Fluid as MD
import Liri.Settei
import io.liri.Fluo.Settings

ModulePage {
    id: page

    // Values of io.liri.fluo.BackgroundMode
    readonly property int solid: 0
    readonly property int wallpaper: 3
    // Empty is the wallpaper that comes with the shell
    readonly property var wallpapers: [""].concat(SettingsApp.wallpapers)

    title: qsTr("Background")

    Settings {
        id: settings

        schema: "io.liri.fluo.background"
    }

    SettingsGroup {
        width: parent.width

        ComboRow {
            text: qsTr("Style")
            value: settings.mode
            options: [
                {
                    value: 3,
                    text: qsTr("Wallpaper")
                },
                {
                    value: 0,
                    text: qsTr("Solid color")
                },
                {
                    value: 1,
                    text: qsTr("Horizontal gradient")
                },
                {
                    value: 2,
                    text: qsTr("Vertical gradient")
                }
            ]
            onChosen: value => settings.mode = value
        }
    }

    SettingsGroup {
        width: parent.width
        title: qsTr("Wallpaper")
        rowSpacing: 8
        visible: settings.mode === page.wallpaper

        Flow {
            width: parent.width
            spacing: 8

            Repeater {
                model: page.wallpapers

                delegate: T.ItemDelegate {
                    id: tile

                    required property string modelData
                    readonly property bool current: settings.pictureUrl === modelData

                    width: 144
                    height: 96
                    padding: 4
                    text: modelData ? modelData.substring(modelData.lastIndexOf("/") + 1) : qsTr("Default")
                    onClicked: settings.pictureUrl = modelData

                    background: Rectangle {
                        radius: 16
                        color: MD.Style.surfaceContainerColor
                        border.width: tile.current || tile.visualFocus ? 3 : 0
                        border.color: MD.Style.primaryColor
                    }

                    contentItem: Item {
                        Image {
                            id: thumbnail

                            anchors.fill: parent
                            anchors.margins: 2
                            source: tile.modelData
                            sourceSize: Qt.size(288, 192)
                            fillMode: Image.PreserveAspectCrop
                            asynchronous: true
                        }

                        MD.Label {
                            anchors.centerIn: parent
                            visible: thumbnail.status !== Image.Ready
                            text: tile.text
                        }
                    }
                }
            }
        }

        MD.TextField {
            id: pictureField

            width: parent.width
            label: qsTr("Picture path or URL")
            text: settings.pictureUrl
            onEditingFinished: {
                settings.pictureUrl = text;
                text = Qt.binding(() => settings.pictureUrl);
            }
        }
    }

    SettingsGroup {
        width: parent.width
        visible: settings.mode === page.wallpaper

        ComboRow {
            text: qsTr("Picture placement")
            value: settings.fillMode
            options: [
                {
                    value: 0,
                    text: qsTr("Stretch")
                },
                {
                    value: 1,
                    text: qsTr("Fit")
                },
                {
                    value: 2,
                    text: qsTr("Fill")
                },
                {
                    value: 3,
                    text: qsTr("Tile")
                },
                {
                    value: 4,
                    text: qsTr("Tile vertically")
                },
                {
                    value: 5,
                    text: qsTr("Tile horizontally")
                },
                {
                    value: 6,
                    text: qsTr("Center")
                }
            ]
            onChosen: value => settings.fillMode = value
        }
    }

    ColorGroup {
        width: parent.width
        title: settings.mode === page.solid ? qsTr("Color") : qsTr("First color")
        visible: settings.mode !== page.wallpaper
        value: settings.primaryColor
        onChosen: value => settings.primaryColor = value
    }

    ColorGroup {
        width: parent.width
        title: qsTr("Second color")
        visible: settings.mode !== page.wallpaper && settings.mode !== page.solid
        value: settings.secondaryColor
        onChosen: value => settings.secondaryColor = value
    }
}
