// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import Fluid as MD

import qs.Modules.StatusArea

FeatureTile {
    readonly property var devices: SystemStatus.bluetoothDevices

    text: qsTr("Bluetooth")
    supportingText: {
        if (!checked)
            return qsTr("Off");
        if (devices.length === 1)
            return devices[0].name;
        return devices.length > 1 ? qsTr("%n device(s)", "", devices.length) : qsTr("On");
    }
    iconName: checked ? MD.Symbols.bluetooth : MD.Symbols.bluetoothDisabled
    checked: SystemStatus.bluetoothAdapter?.enabled ?? false
    hasDetails: true
    visible: SystemStatus.bluetoothAdapter !== null
    onToggleRequested: SystemStatus.bluetoothAdapter.enabled = !checked
}
