// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import Fluid as MD

// Something to read, not to change
MD.ListItem {
    width: parent?.width ?? 0
    segmented: true
    focusPolicy: Qt.NoFocus
    hoverEnabled: false
}
