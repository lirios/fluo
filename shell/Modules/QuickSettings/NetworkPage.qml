// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Layouts
import Quickshell
import Quickshell.Networking
import Fluid as MD

import qs.Modules.StatusArea

DetailPage {
    id: page

    // Network asking for its password
    property var passwordNetwork: null

    title: qsTr("Wi-Fi")

    // Scans only while the page is shown
    Binding {
        target: SystemStatus.wifiDevice
        property: "scannerEnabled"
        value: true
        when: SystemStatus.wifiDevice !== null && Networking.wifiEnabled
    }

    MD.Label {
        Layout.fillWidth: true
        Layout.margins: MD.Tokens.measurement.space200
        horizontalAlignment: Text.AlignHCenter
        color: MD.Style.onSurfaceVariantColor
        text: Networking.wifiEnabled ? qsTr("Searching for networks…") : qsTr("Wi-Fi is off")
        visible: !Networking.wifiEnabled || networks.count === 0
    }

    Repeater {
        id: networks

        // Connected first, then known, then by signal strength
        model: ScriptModel {
            values: Networking.wifiEnabled ? Array.from(SystemStatus.wifiDevice?.networks.values ?? []).sort((a, b) => (b.connected - a.connected) || (b.known - a.known) || (b.signalStrength - a.signalStrength)) : []
        }

        delegate: ColumnLayout {
            id: entry

            required property var modelData

            property bool failed: false
            readonly property bool open: modelData.security === WifiSecurityType.Open || modelData.security === WifiSecurityType.Owe
            readonly property bool askingPassword: page.passwordNetwork === modelData

            function submit() {
                if (password.text === "")
                    return;
                failed = false;
                modelData.connectWithPsk(password.text);
                page.passwordNetwork = null;
            }

            Layout.fillWidth: true
            spacing: 0

            Connections {
                target: entry.modelData

                function onConnectionFailed() {
                    entry.failed = true;
                }
            }

            DeviceRow {
                text: entry.modelData.name
                iconName: SystemStatus.signalIcon(entry.modelData.signalStrength)
                current: entry.modelData.connected
                supportingText: {
                    if (entry.modelData.stateChanging)
                        return qsTr("Connecting…");
                    if (entry.failed)
                        return qsTr("Connection failed");
                    if (entry.modelData.connected)
                        return qsTr("Connected, click to disconnect");
                    if (entry.modelData.known)
                        return qsTr("Saved");
                    return entry.open ? qsTr("Open") : qsTr("Secured");
                }

                onClicked: {
                    const retry = entry.failed && !entry.open;
                    entry.failed = false;

                    if (entry.modelData.connected)
                        entry.modelData.disconnect();
                    else if (!retry && (entry.modelData.known || entry.open))
                        entry.modelData.connect();
                    else
                        page.passwordNetwork = entry.askingPassword ? null : entry.modelData;
                }
            }

            RowLayout {
                Layout.fillWidth: true
                visible: entry.askingPassword

                onVisibleChanged: {
                    password.clear();
                    if (visible)
                        password.forceActiveFocus();
                }

                MD.TextField {
                    id: password

                    Layout.fillWidth: true
                    fieldStyle: MD.TextField.Outlined
                    placeholderText: qsTr("Password")
                    echoMode: TextInput.Password
                    onAccepted: entry.submit()
                }

                MD.Button {
                    type: MD.Button.Filled
                    text: qsTr("Connect")
                    enabled: password.text !== ""
                    onClicked: entry.submit()
                }
            }
        }
    }
}
