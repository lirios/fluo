// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import Fluid as MD

// Colored circle with the user's initial, for users without a picture
Rectangle {
    id: avatar

    // The name whose initial shows. It picks the color too, so an account looks
    // the same wherever it is shown.
    property string name

    readonly property var colors: [MD.Tokens.palette.primary30, MD.Tokens.palette.primary40, MD.Tokens.palette.secondary30, MD.Tokens.palette.secondary40, MD.Tokens.palette.tertiary30, MD.Tokens.palette.tertiary40, MD.Tokens.palette.error30, MD.Tokens.palette.error40]

    // FNV-1a, which spreads similar names over the colors
    function colorIndex(text: string): int {
        let hash = 0x811c9dc5;
        for (let i = 0; i < text.length; ++i)
            hash = Math.imul(hash ^ text.charCodeAt(i), 0x01000193);
        return (hash >>> 16) % colors.length;
    }

    radius: width / 2
    color: colors[colorIndex(avatar.name)]

    MD.Label {
        anchors.centerIn: parent

        typescale: MD.Tokens.typescale.displayLarge
        font.pixelSize: avatar.height / 2
        lineHeight: avatar.height / 2
        text: avatar.name.charAt(0).toUpperCase()
        color: MD.Tokens.palette.white
    }
}
