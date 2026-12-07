// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import Fluid as MD

// Colored circle with the user's initial, for users without a picture
Rectangle {
    id: avatar

    readonly property var colors: [
        MD.Tokens.palette.primary30,
        MD.Tokens.palette.primary40,
        MD.Tokens.palette.secondary30,
        MD.Tokens.palette.secondary40,
        MD.Tokens.palette.tertiary30,
        MD.Tokens.palette.tertiary40,
        MD.Tokens.palette.error30,
        MD.Tokens.palette.error40
    ]

    radius: width / 2
    color: colors[Math.floor(LockScreenState.avatarSeed * colors.length)]

    MD.Label {
        anchors.centerIn: parent

        typescale: MD.Tokens.typescale.displayLarge
        font.pixelSize: avatar.height / 2
        lineHeight: avatar.height / 2
        text: LockScreenState.userDisplayName.charAt(0).toUpperCase()
        color: MD.Tokens.palette.white
    }
}
