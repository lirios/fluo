// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

pragma ComponentBehavior: Bound

import QtQuick
import Fluid as MD
import Fluo.Services.Screens
import io.liri.Fluo.Settings

// The screens as they are on the desktop, to be dragged where they are on the
// desk
Rectangle {
    id: arrangement

    // The name of the selected screen
    property string current
    // Around the screens, to drag them there
    readonly property real margin: 40
    // How large a logical pixel is
    readonly property real factor: Math.min((width - margin * 2) / Math.max(1, Screens.desktop.width), (height - margin * 2) / Math.max(1, Screens.desktop.height))

    signal selected(string name)

    implicitHeight: 260
    radius: MD.Tokens.shape.cornerValueLarge
    color: MD.Style.surfaceContainerColor
    clip: true

    Item {
        id: desktop

        anchors.centerIn: parent
        width: Screens.desktop.width * arrangement.factor
        height: Screens.desktop.height * arrangement.factor

        Repeater {
            model: Screens.screens

            ScreenTile {
                factor: arrangement.factor
                selected: name === arrangement.current
                onChosen: arrangement.selected(name)
            }
        }
    }
}
