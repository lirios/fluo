// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

pragma Singleton

import Quickshell

// Shared by all modal dialogs, so that only one of them is open at a time
Singleton {
    // The open dialog, if any
    property var current: null
}
