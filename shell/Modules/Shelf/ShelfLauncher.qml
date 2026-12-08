// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import Quickshell
import Fluid as MD

import qs.Theme

ShelfDelegate {
    id: control

    contentItem: MD.Symbol {
        implicitWidth: Theme.shelfIconSize
        implicitHeight: Theme.shelfIconSize

        name: MD.Symbols.apps
        iconWidth: Theme.shelfIconSize
        iconHeight: Theme.shelfIconSize
        color: MD.Style.onPrimaryContainerColor
        Accessible.ignored: true
    }

    onClicked: launcher.visible = !launcher.visible

    Launcher {
        id: launcher

        anchor.item: control
        popupCatcher: shelfWindow.popupCatcher
        availableHeight: (shelfWindow.screen?.height ?? 0) - Theme.shelfHeight
    }
}
