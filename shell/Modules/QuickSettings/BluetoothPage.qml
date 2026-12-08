// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Layouts
import Quickshell
import Fluid as MD

import qs.Modules.StatusArea

// Connects and disconnects paired devices. Pairing needs an agent, which the
// shell doesn't provide.
DetailPage {
    id: page

    readonly property var adapter: SystemStatus.bluetoothAdapter

    title: qsTr("Bluetooth")

    MD.Label {
        Layout.fillWidth: true
        Layout.margins: MD.Tokens.measurement.space200
        horizontalAlignment: Text.AlignHCenter
        color: MD.Style.onSurfaceVariantColor
        text: page.adapter?.enabled ? qsTr("No paired devices") : qsTr("Bluetooth is off")
        visible: !page.adapter?.enabled || devices.count === 0
    }

    Repeater {
        id: devices

        model: ScriptModel {
            values: page.adapter?.enabled ? page.adapter.devices.values.filter(d => d.paired) : []
        }

        delegate: DeviceRow {
            required property var modelData

            text: modelData.name
            iconName: modelData.connected ? MD.Symbols.bluetoothConnected : MD.Symbols.bluetooth
            current: modelData.connected
            supportingText: {
                if (!modelData.connected)
                    return qsTr("Not connected");
                if (modelData.batteryAvailable)
                    return qsTr("Connected · %1% battery").arg(Math.round(modelData.battery * 100));
                return qsTr("Connected");
            }

            onClicked: {
                if (modelData.connected)
                    modelData.disconnect();
                else
                    modelData.connect();
            }
        }
    }
}
