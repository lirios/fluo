// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import Fluid as MD

import qs.Modules.StatusArea
import qs.Modules.StatusArea.Indicators

// Charge and time left, in words
StatusIndicator {
    iconName: SystemStatus.batteryIcon()
    text: SystemStatus.batteryText()
    color: MD.Style.onSurfaceVariantColor
    visible: SystemStatus.battery.isPresent
}
