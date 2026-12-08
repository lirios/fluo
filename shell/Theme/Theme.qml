// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

pragma Singleton

import Quickshell
import Fluid as MD

Singleton {
    readonly property real shelfIconSize: MD.Tokens.iconButton.iconSizeExtraLarge
    readonly property real shelfPadding: 8
    readonly property real shelfHeight: shelfIconSize + (shelfPadding * 2)
    // How far icons rise above the shelf while their app starts
    readonly property real shelfBounceHeight: shelfHeight / 2
    readonly property real statusAreaIconSize: MD.Tokens.iconButton.iconSizeExtraSmall

    readonly property real statusPillHeight: 40
    readonly property real quickSettingsWidth: 360
    readonly property real calendarWidth: 328
    readonly property real notificationListMaxHeight: 480

    readonly property real launcherIconSize: 48
    readonly property int launcherColumns: 5
    readonly property int launcherMaxRows: 5
    // 600 wide popup, less its padding
    readonly property real launcherWidth: 552
    readonly property real launcherCellHeight: 112
}
