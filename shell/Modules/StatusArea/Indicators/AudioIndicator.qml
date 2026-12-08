// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import qs.Modules.StatusArea

StatusIndicator {
    iconName: SystemStatus.audioIcon()
    visible: SystemStatus.sink !== null
}
