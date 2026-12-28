// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

pragma ComponentBehavior: Bound

import QtQuick
import Fluid as MD
import io.liri.Fluo.Settings

// A screen to select
MD.ListItem {
    id: row

    required property string name
    required property string modelName
    required property bool builtIn
    required property bool shown
    required property var resolution

    width: parent?.width ?? 0
    segmented: true
    text: ScreenNames.title(name, modelName, builtIn)
    supportingText: shown ? ScreenNames.resolution(resolution) : qsTr("Off")
    leading: MD.Symbol {
        name: ScreenNames.symbol(row.builtIn)
        color: row.highlighted ? MD.Style.onSecondaryContainerColor : MD.Style.onSurfaceVariantColor
    }
}
