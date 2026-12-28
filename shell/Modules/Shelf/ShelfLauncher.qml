// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import Quickshell.Wayland
import Fluid as MD
import Fluo.Compositor

import qs.Components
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

    // Whether a fullscreen window hides the shelf. Another screen may have the
    // active window.
    function isCovered(): bool {
        const here = toplevel => toplevel?.screens.includes(shelfWindow.screen) ?? false;
        const active = ToplevelManager.activeToplevel;
        if (here(active))
            return active.fullscreen;
        return ToplevelManager.toplevels.values.some(toplevel => toplevel.fullscreen && !toplevel.minimized && here(toplevel));
    }

    Connections {
        target: Compositor

        function onShortcut(name: string, pressed: bool, time: int) {
            // Only the launcher of the screen the user is at answers
            if (name !== "main-menu" || !pressed || shelfWindow.screen !== ActiveScreen.screen)
                return;
            // It would open unseen below a fullscreen window, holding the keyboard
            if (!launcher.visible && control.isCovered())
                return;
            launcher.visible = !launcher.visible;
        }
    }
}
