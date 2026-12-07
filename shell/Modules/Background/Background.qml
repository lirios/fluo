// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import Quickshell
import Quickshell.Wayland

import qs.Settings

Variants {
    model: Quickshell.screens

    PanelWindow {
        id: backgroundWindow

        required property ShellScreen modelData
        readonly property bool darkMode: Application.styleHints.colorScheme === Qt.ColorScheme.Dark
        readonly property int imageFillMode: {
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

        screen: modelData
        focusable: false
        exclusionMode: ExclusionMode.Ignore
        color: "black"
        WlrLayershell.layer: WlrLayer.Background
        WlrLayershell.namespace: "fluo:background"

        anchors {
            top: true
            bottom: true
            left: true
            right: true
        }

        BackgroundView {
            anchors.fill: parent
            mode: BackgroundSettings.mode
            primaryColor: BackgroundSettings.primaryColor
            secondaryColor: BackgroundSettings.secondaryColor
            imageFillMode: backgroundWindow.imageFillMode
            imageSource: {
                if (BackgroundSettings.pictureUrl) {
                    return "file://" + Quickshell.shellPath(BackgroundSettings.pictureUrl);
                } else {
                    return "file://" + Quickshell.shellPath(backgroundWindow.darkMode ? "../wallpapers/fluo-dark.png" : "../wallpapers/fluo-light.png");
                }
            }
            shaderSource: "file://" + Quickshell.shellPath("Shaders/reveal.frag.qsb")
        }
    }
}
