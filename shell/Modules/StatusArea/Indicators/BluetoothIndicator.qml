// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import Fluid as MD

import qs.Modules.StatusArea

// Shown while a device is connected
StatusIndicator {
    iconName: MD.Symbols.bluetoothConnected
    visible: SystemStatus.bluetoothDevices.length > 0
}
