// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import Quickshell

import qs.Settings

// BackgroundView configured by BackgroundSettings
BackgroundView {
    readonly property bool darkMode: Application.styleHints.colorScheme === Qt.ColorScheme.Dark
    imageFillMode: {
        switch (BackgroundSettings.fillMode) {
        case BackgroundSettings.FillMode.PreserveAspectFit:
            return Image.PreserveAspectFit;
        case BackgroundSettings.FillMode.PreserveAspectCrop:
            return Image.PreserveAspectCrop;
        case BackgroundSettings.FillMode.Tile:
            return Image.Tile;
        case BackgroundSettings.FillMode.TileVertically:
            return Image.TileVertically;
        case BackgroundSettings.FillMode.TileHorizontally:
            return Image.TileHorizontally;
        case BackgroundSettings.FillMode.Pad:
            return Image.Pad;
        default:
            return Image.Stretch;
        }
    }

    mode: BackgroundSettings.mode
    primaryColor: BackgroundSettings.primaryColor
    secondaryColor: BackgroundSettings.secondaryColor
    imageSource: {
        const picture = BackgroundSettings.pictureUrl;
        if (!picture)
            return "file://" + Quickshell.shellPath(darkMode ? "../wallpapers/fluo-dark.png" : "../wallpapers/fluo-light.png");
        // A URL, such as the file:// ones the wallpaper portal writes
        if (/^[a-z][a-z0-9+.-]*:/i.test(picture))
            return picture;
        if (picture.startsWith("/"))
            return "file://" + picture;
        // Relative to the shell, like the bundled wallpapers
        return "file://" + Quickshell.shellPath(picture);
    }
    shaderSource: "file://" + Quickshell.shellPath("Shaders/reveal.frag.qsb")
}
