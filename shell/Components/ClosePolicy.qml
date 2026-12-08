// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQml

// What the user can do to close a popup, a context menu or a modal dialog.
// Flags that can be combined, named after the ones of Qt Quick's Popup.
QtObject {
    enum Flag {
        NoAutoClose = 0,
        CloseOnPressOutside = 1,
        CloseOnReleaseOutside = 2,
        CloseOnEscape = 4
    }
}
