// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import Fluid as MD

import qs.Modules.StatusArea

StatusIndicator {
    iconName: SystemStatus.wired ? MD.Symbols.lan : SystemStatus.wifiIcon()
    visible: SystemStatus.wired || SystemStatus.wifiDevice !== null
}
