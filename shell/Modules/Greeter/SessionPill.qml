// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Layouts
import Fluid as MD

import qs.Modules.QuickSettings
import qs.Modules.StatusArea
import qs.Modules.StatusArea.Indicators
import qs.Theme

// The pill with the session to log in to, and the popup to choose another
StatusPill {
    id: pill

    // The popup was closed, so the keyboard can go back
    signal closed

    open: popup.visible
    focusPolicy: Qt.TabFocus
    Accessible.name: qsTr("Session, %1").arg(GreeterState.session.name)

    onClicked: popup.visible = !popup.visible

    contentItem: Item {
        implicitWidth: indicator.implicitWidth
        implicitHeight: indicator.implicitHeight

        StatusIndicator {
            id: indicator

            anchors.centerIn: parent
            iconName: MD.Symbols.desktopWindows
            text: GreeterState.session.name
            color: pill.contentColor
        }
    }

    StatusPopup {
        id: popup

        anchor.item: pill

        onVisibleChanged: {
            if (!visible)
                pill.closed();
        }

        ColumnLayout {
            width: Theme.quickSettingsWidth
            spacing: 0

            MD.Label {
                Layout.bottomMargin: MD.Tokens.measurement.space100

                typescale: MD.Tokens.typescale.titleMedium
                text: qsTr("Session")
            }

            Repeater {
                model: GreeterState.sessions

                DeviceRow {
                    required property var modelData

                    text: modelData.name
                    iconName: MD.Symbols.desktopWindows
                    current: GreeterState.session.id === modelData.id
                    onClicked: {
                        popup.visible = false;
                        GreeterState.chooseSession(modelData.id);
                    }
                }
            }
        }
    }
}
