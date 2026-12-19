// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Layouts
import Quickshell
import Fluid as MD
import Fluo.Dialogs

// Asks the user to allow or deny what an application wants, for the portal.
// The texts come with the request, or are written here when it has a kind.
//
// Every text of the request may come from an application: it is shown as plain
// text.
PortalDialog {
    id: dialog

    property string kind
    property string subject
    property url image
    property string body
    property string denyLabel
    property string grantLabel
    property var choices: []
    // The value picked for each choice
    property var selection: []

    // The choices of a request about running in the background, which come
    // without labels
    function backgroundChoices(choices: var): var {
        const labels = {
            "allow": qsTr("Allow"),
            "forbid": qsTr("Don’t allow")
        };
        return choices.map(choice => ({
                    "id": choice.id,
                    "label": choice.label,
                    "selected": choice.selected,
                    "options": choice.options.map(option => ({
                                "id": option.id,
                                "label": labels[option.id] ?? option.id
                            }))
                }));
    }

    // The name of an application, or its ID when it is not installed
    function appName(appId: string): string {
        return DesktopEntries.byId(appId)?.name ?? appId;
    }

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

    Image {
        Layout.alignment: Qt.AlignHCenter
        Layout.preferredWidth: dialog.kind === "account" ? 96 : 360
        Layout.preferredHeight: dialog.kind === "account" ? 96 : 220

        asynchronous: true
        // The same file may hold another picture the next time
        cache: false
        fillMode: Image.PreserveAspectFit
        source: dialog.image
        sourceSize.width: 720
        sourceSize.height: 440
        visible: dialog.image.toString() !== ""
    }

    MD.Label {
        Layout.fillWidth: true

        text: dialog.subject
        textFormat: Text.PlainText
        typescale: MD.Tokens.typescale.titleMedium
        horizontalAlignment: Text.AlignHCenter
        wrapMode: MD.Label.Wrap
        maximumLineCount: 2
        visible: text !== ""
    }

    MD.Label {
        Layout.fillWidth: true

        text: dialog.body
        textFormat: Text.PlainText
        typescale: MD.Tokens.typescale.bodyMedium
        wrapMode: MD.Label.Wrap
        maximumLineCount: 10
        visible: text !== ""
    }

    // Scrolls when there are many
    Flickable {
        Layout.fillWidth: true
        Layout.preferredHeight: Math.min(contentHeight, 336)

        boundsBehavior: Flickable.StopAtBounds
        clip: true
        contentHeight: choiceColumn.implicitHeight
        contentWidth: width
        implicitWidth: choiceColumn.implicitWidth
        visible: dialog.choices.length > 0

        ColumnLayout {
            id: choiceColumn

            width: parent.width
            spacing: MD.Tokens.measurement.space200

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
                        visible: !choice.yesOrNo && text !== ""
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
        }
    }

    Connections {
        target: Dialogs

        function onAccessRequested(ticket: int, appId: string, kind: string, subject: string, image: string, title: string, subtitle: string, body: string, denyLabel: string, grantLabel: string, icon: string, choices: var) {
            const app = appId ? dialog.appName(appId) : qsTr("An application");
            dialog.kind = kind;
            // Part of the text rather than a line of its own
            dialog.subject = kind === "background" ? "" : subject;
            dialog.image = image;
            switch (kind) {
            case "account":
                dialog.title = qsTr("Share your details?");
                dialog.text = qsTr("%1 wants to know your name and picture.").arg(app);
                break;
            case "wallpaper":
                dialog.title = qsTr("Change the wallpaper?");
                dialog.text = qsTr("%1 wants to use this picture as the wallpaper.").arg(app);
                break;
            case "background":
                dialog.title = qsTr("Run in the background?");
                dialog.text = qsTr("%1 is running without a window.").arg(subject || app);
                break;
            case "usb":
                dialog.title = qsTr("Allow access to USB devices?");
                dialog.text = qsTr("%1 wants to use these devices.").arg(app);
                break;
            default:
                dialog.title = title;
                dialog.text = subtitle;
            }
            dialog.body = body;
            dialog.denyLabel = denyLabel;
            dialog.grantLabel = grantLabel;
            if (kind === "wallpaper") {
                dialog.denyLabel = qsTr("Cancel");
                dialog.grantLabel = qsTr("Set wallpaper");
            }
            if (kind === "background") {
                dialog.denyLabel = qsTr("Not now");
                dialog.grantLabel = qsTr("OK");
                choices = dialog.backgroundChoices(choices);
            }
            dialog.iconSource = icon ? Quickshell.iconPath(icon, true) : "";
            dialog.selection = choices.map(choice => choice.selected);
            dialog.choices = choices;
            dialog.ticket = ticket;
            dialog.present();
        }
    }
}
