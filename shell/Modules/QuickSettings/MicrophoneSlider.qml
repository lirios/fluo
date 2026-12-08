// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import Fluid as MD

import qs.Modules.StatusArea

// Gain of the default audio input
AudioSlider {
    node: SystemStatus.source
    iconName: SystemStatus.source?.audio?.muted ? MD.Symbols.micOff : MD.Symbols.mic
    visible: SystemStatus.source !== null
}
