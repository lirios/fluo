// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

pragma Singleton

import QtQuick
import Quickshell
import Fluo.Compositor

// The screen the user is at, for what is only shown on one of them. The
// compositor says which one it is. What is shown already should stay where it
// is, so read this when something appears, and do not bind to it.
Singleton {
    id: activeScreen

    readonly property ShellScreen screen: Quickshell.screens.find(screen => screen.name === Compositor.activeOutput) ?? Quickshell.screens[0] ?? null

    // The given screen while it is plugged in, or else another one
    function present(screen: ShellScreen): ShellScreen {
        return Quickshell.screens.includes(screen) ? screen : (Quickshell.screens[0] ?? null);
    }
}
