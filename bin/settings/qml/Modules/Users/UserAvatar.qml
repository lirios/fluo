// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import QtQuick.Effects
import Fluid as MD

// The picture of an account, cut into a circle, or a symbol if it has none
Item {
    id: avatar

    property url source
    property int size: 40

    implicitWidth: size
    implicitHeight: size

    Image {
        id: picture

        anchors.fill: parent
        source: avatar.source
        sourceSize: Qt.size(avatar.size * 2, avatar.size * 2)
        fillMode: Image.PreserveAspectCrop
        asynchronous: true
        // Shown as it is, square, where there are no shaders to cut it
        visible: GraphicsInfo.api === GraphicsInfo.Software && status === Image.Ready
    }

    Rectangle {
        id: circle

        anchors.fill: parent
        radius: width / 2
        layer.enabled: true
        visible: false
    }

    MultiEffect {
        anchors.fill: parent
        source: picture
        visible: picture.status === Image.Ready && !picture.visible
        maskEnabled: true
        maskSource: circle
        maskThresholdMin: 0.5
        maskSpreadAtMin: 1
    }

    MD.Symbol {
        anchors.centerIn: parent
        visible: picture.status !== Image.Ready
        name: MD.Symbols.accountCircle
        iconWidth: avatar.size
        iconHeight: avatar.size
    }
}
