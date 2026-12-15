// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

pragma ComponentBehavior: Bound

import QtQuick
import Fluid as MD
import io.liri.Fluo.Settings

// The modules in their groups, as in the settings of Android
Item {
    id: list

    // The highlighted module, if any
    property string currentModule

    signal moduleSelected(string moduleId)

    MD.AppBar {
        id: appBar

        anchors.top: parent.top
        anchors.left: parent.left
        anchors.right: parent.right
        title: qsTr("Settings")
        variant: MD.AppBar.MediumFlexible
        scrollTarget: flickable
    }

    Flickable {
        id: flickable

        anchors.top: appBar.bottom
        anchors.bottom: parent.bottom
        anchors.left: parent.left
        anchors.right: parent.right
        contentWidth: width
        contentHeight: column.height + 24
        boundsBehavior: Flickable.StopAtBounds
        clip: true

        Column {
            id: column

            x: 16
            width: flickable.width - 32
            spacing: 16

            Repeater {
                model: ModuleRegistry.groups

                delegate: SettingsGroup {
                    id: group

                    required property string modelData
                    required property int index

                    width: column.width
                    title: modelData

                    Repeater {
                        model: ModuleRegistry.modules.filter(entry => entry.group === group.index)

                        delegate: MD.ListItem {
                            id: item

                            required property var modelData

                            width: parent?.width ?? 0
                            segmented: true
                            highlighted: list.currentModule === modelData.moduleId
                            text: modelData.title
                            supportingText: modelData.summary
                            onClicked: list.moduleSelected(modelData.moduleId)

                            leading: Rectangle {
                                implicitWidth: 40
                                implicitHeight: 40
                                radius: width / 2
                                color: item.highlighted ? MD.Style.primaryColor : MD.Style.primaryContainerColor

                                MD.Symbol {
                                    anchors.centerIn: parent
                                    name: item.modelData.symbol
                                    color: item.highlighted ? MD.Style.onPrimaryColor : MD.Style.onPrimaryContainerColor
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
