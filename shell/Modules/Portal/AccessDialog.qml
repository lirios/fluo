// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Layouts
import Quickshell
import Fluid as MD
import Fluo.Dialogs

// Asks the user to allow or deny what an application wants, for the portal.
//
// Every text of the request may come from an application: it is shown as plain
// text.
PortalDialog {
    id: dialog

    property string body
    property string denyLabel
    property string grantLabel
    property var choices: []
    // The value picked for each choice
    property var selection: []

    function answer(granted: bool) {
        if (!granted) {
            dialog.refuse();
            return;
        }
        const ticket = dialog.finish();
        if (ticket)
            Dialogs.grant(ticket, dialog.selection);
    }

    // Deny has the focus, so that a stray key press does no harm
    initialFocus: denyButton

    actions: [
        MD.Button {
            id: denyButton

            type: MD.Button.Text
            text: dialog.denyLabel || qsTr("Deny")
            onClicked: dialog.answer(false)
        },
        MD.Button {
            type: MD.Button.Text
            text: dialog.grantLabel || qsTr("Allow")
            enabled: dialog.armed
            onClicked: dialog.answer(true)
        }
    ]

    MD.Label {
        Layout.fillWidth: true

        text: dialog.body
        textFormat: Text.PlainText
        typescale: MD.Tokens.typescale.bodyMedium
        wrapMode: MD.Label.Wrap
        maximumLineCount: 10
        visible: text !== ""
    }

    Repeater {
        model: dialog.choices

        ColumnLayout {
            id: choice

            required property var modelData
            required property int index

            readonly property bool yesOrNo: modelData.options.length === 0

            Layout.fillWidth: true
            spacing: 0

            MD.CheckBox {
                Layout.fillWidth: true

                text: choice.modelData.label
                checked: choice.modelData.selected === "true"
                visible: choice.yesOrNo
                onToggled: dialog.selection[choice.index] = checked ? "true" : "false"
            }

            MD.Label {
                Layout.fillWidth: true

                text: choice.modelData.label
                textFormat: Text.PlainText
                typescale: MD.Tokens.typescale.titleSmall
                visible: !choice.yesOrNo
            }

            Repeater {
                model: choice.modelData.options

                MD.RadioButton {
                    required property var modelData

                    Layout.fillWidth: true

                    text: modelData.label
                    checked: modelData.id === choice.modelData.selected
                    onToggled: {
                        if (checked)
                            dialog.selection[choice.index] = modelData.id;
                    }
                }
            }
        }
    }

    Connections {
        target: Dialogs

        function onAccessRequested(ticket: int, appId: string, title: string, subtitle: string, body: string, denyLabel: string, grantLabel: string, icon: string, choices: var) {
            dialog.title = title;
            dialog.text = subtitle;
            dialog.body = body;
            dialog.denyLabel = denyLabel;
            dialog.grantLabel = grantLabel;
            dialog.iconSource = icon ? Quickshell.iconPath(icon, true) : "";
            dialog.selection = choices.map(choice => choice.selected);
            dialog.choices = choices;
            dialog.ticket = ticket;
            dialog.present();
        }
    }
}
