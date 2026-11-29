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
}
