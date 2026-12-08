// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import qs.Modules.StatusArea

// Volume of the default audio output
AudioSlider {
    node: SystemStatus.sink
    iconName: SystemStatus.audioIcon()
    visible: SystemStatus.sink !== null
}
