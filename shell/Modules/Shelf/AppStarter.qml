// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

pragma Singleton

import QtQuick
import Quickshell
import Fluo.Session

import "AppLauncher.js" as AppLauncher

// Starts applications through fluo-session, which gives them the session's
// environment and, under systemd, a scope of their own. Without the session,
// as under another compositor, the shell runs them itself.
Singleton {
    // Takes a desktop entry, and optionally one of its actions; returns
    // whether anything was started
    function start(entry: var, action: var): bool {
        if (!entry)
            return false;

        if (Session.canLaunch && entry.id) {
            if (action)
                Session.launchAction(entry.id, action.id);
            else
                Session.launchApplication(entry.id);
            return true;
        }

        const command = AppLauncher.buildCommand(action ?? entry);
        if (!command)
            return false;
        Quickshell.execDetached(command);
        return true;
    }
}
