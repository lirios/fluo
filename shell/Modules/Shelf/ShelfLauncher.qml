// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import Quickshell
import Quickshell.Wayland
import Fluid as MD
import Fluo.Compositor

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
        availableHeight: (shelfWindow.screen?.height ?? 0) - Theme.shelfHeight
    }

    Connections {
        target: Compositor

        function onShortcut(name: string, pressed: bool, time: int) {
            // The launcher of the first screen answers for all of them
            if (name !== "main-menu" || !pressed || shelfWindow.screen !== Quickshell.screens[0])
                return;
            // It would open unseen below a fullscreen window, holding the keyboard
            if (!launcher.visible && ToplevelManager.activeToplevel?.fullscreen)
                return;
            launcher.visible = !launcher.visible;
        }
    }
}
