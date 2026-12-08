// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import Fluid as MD

import qs.Modules.Notifications

FeatureTile {
    text: qsTr("Do not disturb")
    supportingText: checked ? qsTr("On") : qsTr("Off")
    iconName: checked ? MD.Symbols.doNotDisturbOn : MD.Symbols.doNotDisturbOff
    checked: NotificationState.doNotDisturb
    onToggleRequested: NotificationState.doNotDisturb = !NotificationState.doNotDisturb
}
