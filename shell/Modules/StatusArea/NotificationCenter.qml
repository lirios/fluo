// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Layouts
import Quickshell
import Quickshell.Services.Notifications
import Fluid as MD

import qs.Modules.Notifications
import qs.Theme

StatusPopup {
    id: popup

    // Height of the screen area above the shelf, which the popup must fit in
    required property real availableHeight

    onVisibleChanged: {
        if (visible)
            NotificationState.openCenter = popup;
        else if (NotificationState.openCenter === popup)
            NotificationState.openCenter = null;
    }

    ColumnLayout {
        width: Theme.quickSettingsWidth
        spacing: MD.Tokens.measurement.space100

        RowLayout {
            Layout.fillWidth: true

            MD.Label {
                Layout.fillWidth: true
                typescale: MD.Tokens.typescale.titleMedium
                text: qsTr("Notifications")
            }

            MD.IconButton {
                type: MD.IconButton.Type.Standard
                text: qsTr("Do not disturb")
                icon.name: NotificationState.doNotDisturb ? MD.Symbols.doNotDisturbOn : MD.Symbols.doNotDisturbOff
                onClicked: NotificationState.doNotDisturb = !NotificationState.doNotDisturb
            }

            MD.Button {
                type: MD.Button.Text
                text: qsTr("Clear all")
                enabled: NotificationState.count > 0
                onClicked: {
                    NotificationState.clear();
                    popup.visible = false;
                }
            }
        }

        MD.Label {
            Layout.fillWidth: true
            Layout.topMargin: MD.Tokens.measurement.space300
            Layout.bottomMargin: MD.Tokens.measurement.space300
            horizontalAlignment: Text.AlignHCenter
            color: MD.Style.onSurfaceVariantColor
            text: qsTr("No notifications")
            visible: NotificationState.count === 0
        }

        ListView {
            Layout.fillWidth: true
            Layout.preferredHeight: Math.min(contentHeight, Theme.notificationListMaxHeight, popup.availableHeight - 120)
            visible: NotificationState.count > 0
            clip: true
            spacing: MD.Tokens.measurement.space50
            boundsBehavior: Flickable.StopAtBounds

            // Newest first
            model: ScriptModel {
                values: Array.from(NotificationState.history).reverse()
            }

            delegate: Rectangle {
                id: entry

                required property Notification modelData

                // The default action is what clicking the entry does
                readonly property var actions: Array.from(modelData?.actions ?? [])
                readonly property var defaultAction: actions.find(a => a.identifier === "default") ?? null

                function invoke(action) {
                    const notification = modelData;
                    popup.visible = false;
                    action.invoke();
                    if (!notification.resident)
                        notification.dismiss();
                }

                width: ListView.view.width
                height: column.implicitHeight + MD.Tokens.measurement.space150 * 2
                radius: MD.Tokens.measurement.space200
                color: MD.Style.surfaceContainerHighestColor

                MouseArea {
                    anchors.fill: parent
                    enabled: entry.defaultAction !== null
                    onClicked: entry.invoke(entry.defaultAction)
                }

                ColumnLayout {
                    id: column

                    anchors.left: parent.left
                    anchors.right: parent.right
                    anchors.top: parent.top
                    anchors.margins: MD.Tokens.measurement.space150
                    spacing: MD.Tokens.measurement.space50

                    RowLayout {
                        Layout.fillWidth: true

                        MD.Label {
                            Layout.fillWidth: true
                            typescale: MD.Tokens.typescale.labelMedium
                            color: MD.Style.onSurfaceVariantColor
                            text: entry.modelData?.appName ?? ""
                            textFormat: Text.PlainText
                            elide: Text.ElideRight
                        }

                        MD.IconButton {
                            type: MD.IconButton.Type.Standard
                            size: MD.IconButton.Size.ExtraSmall
                            text: qsTr("Dismiss")
                            icon.name: MD.Symbols.close
                            onClicked: entry.modelData.dismiss()
                        }
                    }

                    MD.Label {
                        Layout.fillWidth: true
                        typescale: MD.Tokens.typescale.titleSmall
                        text: entry.modelData?.summary ?? ""
                        textFormat: Text.PlainText
                        wrapMode: Text.Wrap
                        maximumLineCount: 2
                        elide: Text.ElideRight
                    }

                    MD.Label {
                        Layout.fillWidth: true
                        typescale: MD.Tokens.typescale.bodyMedium
                        text: entry.modelData?.body ?? ""
                        textFormat: Text.StyledText
                        wrapMode: Text.Wrap
                        maximumLineCount: 4
                        elide: Text.ElideRight
                        visible: text !== ""
                        onLinkActivated: link => Qt.openUrlExternally(link)
                    }

                    Flow {
                        Layout.fillWidth: true
                        spacing: MD.Tokens.measurement.space50
                        visible: entry.actions.some(a => a !== entry.defaultAction)

                        Repeater {
                            model: entry.actions.filter(a => a !== entry.defaultAction)

                            delegate: MD.Button {
                                required property var modelData

                                type: MD.Button.Text
                                text: modelData.text
                                onClicked: entry.invoke(modelData)
                            }
                        }
                    }
                }
            }
        }
    }
}
