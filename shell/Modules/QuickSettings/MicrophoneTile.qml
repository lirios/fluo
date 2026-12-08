// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import Fluid as MD

import qs.Modules.StatusArea

FeatureTile {
    text: qsTr("Microphone")
    supportingText: checked ? qsTr("On") : qsTr("Muted")
    iconName: checked ? MD.Symbols.mic : MD.Symbols.micOff
    checked: !(SystemStatus.source?.audio?.muted ?? true)
    visible: !!SystemStatus.source?.audio
    onToggleRequested: SystemStatus.source.audio.muted = !SystemStatus.source.audio.muted
}
