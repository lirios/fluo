// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import QtQuick.Layouts
import Quickshell
import Fluid as MD
import Fluo.Dialogs

// Asks to confirm the launcher that an application wants to install, for the
// portal.
//
// Every text of the request may come from an application: it is shown as plain
// text.
PortalDialog {
    id: dialog

    property url icon
    // What a web application opens, empty for any other launcher
    property string address
    property bool editableName

    function install() {
        const name = field.text.trim();
        if (!dialog.armed || !name)
            return;
        const ticket = dialog.finish();
        if (ticket)
            Dialogs.choose(ticket, name);
    }

    // Cancel has the focus, so that a stray key press does no harm
    initialFocus: cancelButton

    actions: [
        MD.Button {
            id: cancelButton

            type: MD.Button.Text
            text: qsTr("Cancel")
            onClicked: dialog.refuse()
        },
        MD.Button {
            type: MD.Button.Text
            text: qsTr("Install")
            enabled: dialog.armed && field.text.trim() !== ""
            onClicked: dialog.install()
        }
    ]

    Image {
        Layout.alignment: Qt.AlignHCenter
        Layout.preferredWidth: 64
        Layout.preferredHeight: 64

        asynchronous: true
        cache: false
        fillMode: Image.PreserveAspectFit
        source: dialog.icon
        sourceSize.width: 128
        sourceSize.height: 128
        visible: dialog.icon.toString() !== ""
    }

    MD.TextField {
        id: field

        Layout.fillWidth: true
        Layout.preferredWidth: 360

        fieldStyle: MD.TextField.Outlined
        placeholderText: qsTr("Name")
        readOnly: !dialog.editableName

        Keys.onReturnPressed: dialog.install()
        Keys.onEnterPressed: dialog.install()
    }

    MD.Label {
        Layout.fillWidth: true

        text: dialog.address
        textFormat: Text.PlainText
        typescale: MD.Tokens.typescale.bodyMedium
        wrapMode: MD.Label.WrapAnywhere
        maximumLineCount: 3
        visible: text !== ""
    }

    Connections {
        target: Dialogs

        function onLauncherRequested(ticket: int, appId: string, name: string, icon: string, address: string, editableName: bool) {
            const app = appId ? DesktopEntries.byId(appId)?.name ?? appId : qsTr("An application");
            dialog.title = address ? qsTr("Install web application?") : qsTr("Add launcher?");
            dialog.text = qsTr("%1 wants to add it to your applications.").arg(app);
            dialog.icon = icon;
            dialog.address = address;
            dialog.editableName = editableName;
            field.text = name;
            dialog.ticket = ticket;
            dialog.present();
        }
    }
}
