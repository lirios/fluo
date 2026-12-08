// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import Fluid as MD

import qs.Theme

Row {
    id: root

    property alias typescale: label.typescale
    property alias text: label.text
    property color color: MD.Style.onPrimaryColor
    property alias iconName: symbol.name

    spacing: label.visible ? 4 : 0

    MD.Symbol {
        id: symbol

        name: root.iconName
        implicitWidth: Theme.statusAreaIconSize
        implicitHeight: Theme.statusAreaIconSize
        iconWidth: Theme.statusAreaIconSize
        iconHeight: Theme.statusAreaIconSize
        color: root.color
        Accessible.ignored: true
    }

    MD.Label {
        id: label

        typescale: MD.Tokens.typescale.labelLarge
        color: root.color
        visible: text !== ""
        Accessible.ignored: true
    }
}
