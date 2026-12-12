// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Layouts
import Quickshell
import Quickshell.Widgets
import Fluid as MD
import Fluo.Dialogs

// Asks which application to open a file or a link with, for the portal
PortalDialog {
    id: dialog

    // Desktop file IDs of the applications to pick from
    property var choices: []
    // The one picked the last time
    property string lastChoice

    function pick(appId: string) {
        if (!dialog.armed || !appId)
            return;
        const ticket = dialog.finish();
        if (ticket)
            Dialogs.choose(ticket, appId);
    }

    // Shows `choices`, keeping the highlighted one if it is still there
    function offer(choices: var) {
        const current = dialog.choices[list.currentIndex] ?? dialog.lastChoice;
        dialog.choices = choices;
        list.currentIndex = Math.max(0, choices.indexOf(current));
    }

    title: qsTr("Open with")
    // With an application picked before, Return opens with it again
    initialFocus: dialog.choices.includes(dialog.lastChoice) ? list : cancelButton

    actions: [
        MD.Button {
            id: cancelButton

            type: MD.Button.Text
            text: qsTr("Cancel")
            onClicked: dialog.refuse()
        }
    ]

    MD.Label {
        Layout.fillWidth: true

        text: qsTr("No application can open this.")
        typescale: MD.Tokens.typescale.bodyMedium
        visible: dialog.choices.length === 0
    }

    ListView {
        id: list

        Layout.fillWidth: true
        Layout.preferredWidth: 360
        // Scrolls when there are many
        Layout.preferredHeight: Math.min(contentHeight, 336)

        activeFocusOnTab: true
        boundsBehavior: Flickable.StopAtBounds
        clip: true
        keyNavigationEnabled: true
        model: dialog.choices
        visible: dialog.choices.length > 0

        Keys.onReturnPressed: dialog.pick(dialog.choices[currentIndex] ?? "")
        Keys.onEnterPressed: dialog.pick(dialog.choices[currentIndex] ?? "")
        Keys.onSpacePressed: dialog.pick(dialog.choices[currentIndex] ?? "")

        delegate: MD.ListItem {
            id: item

            required property string modelData
            required property int index

            // Null for one that is not installed
            readonly property DesktopEntry entry: {
                // Looked up again when the installed applications change
                DesktopEntries.applications.values;
                return DesktopEntries.byId(modelData);
            }

            width: ListView.view.width
            focusPolicy: Qt.NoFocus
            highlighted: list.activeFocus && ListView.isCurrentItem
            text: entry?.name ?? modelData
            leading: Component {
                IconImage {
                    implicitSize: MD.Tokens.measurement.space400
                    source: Quickshell.iconPath(item.entry?.icon ?? "", "application-x-executable")
                }
            }

            onClicked: dialog.pick(modelData)
        }
    }

    Connections {
        target: Dialogs

        function onAppChooserRequested(ticket: int, appId: string, choices: var, lastChoice: string, uri: string, filename: string) {
            dialog.lastChoice = lastChoice;
            dialog.text = filename || uri;
            dialog.choices = [];
            list.currentIndex = -1;
            dialog.offer(choices);
            dialog.ticket = ticket;
            dialog.present();
        }

        function onChoicesChanged(ticket: int, choices: var) {
            if (ticket === dialog.ticket)
                dialog.offer(choices);
        }
    }
}
