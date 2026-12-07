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
        if (BackgroundSettings.pictureUrl) {
            return "file://" + Quickshell.shellPath(BackgroundSettings.pictureUrl);
        } else {
            return "file://" + Quickshell.shellPath(darkMode ? "../wallpapers/fluo-dark.png" : "../wallpapers/fluo-light.png");
        }
    }
    shaderSource: "file://" + Quickshell.shellPath("Shaders/reveal.frag.qsb")
}
