// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import Fluid as MD

import qs.Modules.Notifications

StatusIndicator {
    iconName: NotificationState.doNotDisturb ? MD.Symbols.doNotDisturbOn : MD.Symbols.notifications
    text: NotificationState.count > 0 ? String(NotificationState.count) : ""
}
