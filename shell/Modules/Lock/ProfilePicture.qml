// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import QtQuick.Effects
import Quickshell.Widgets
import Fluid as MD
import Fluo.Services.AccountsService

Item {
    implicitWidth: image.implicitWidth
    implicitHeight: image.implicitHeight

    IconImage {
        id: image

        anchors.fill: parent
        asynchronous: true
        implicitSize: 256
        source: Accounts.currentUser?.iconSource ?? ""
        visible: false
    }

    MultiEffect {
        anchors.fill: image
        source: image
        maskEnabled: true
        maskSource: circleMask

        // Avoid jagged lines, see https://forum.qt.io/post/815710
        maskThresholdMin: 0.5
        maskSpreadAtMin: 1.0
    }

    GenericAvatar {
        anchors.fill: parent
        visible: image.source.toString() === "" || image.status === Image.Error
    }

    Item {
        id: circleMask

        width: image.width
        height: image.height
        layer.enabled: true
        layer.samples: 4
        layer.smooth: true
        visible: false

        Rectangle {
            width: image.width
            height: image.height
            radius: width / 2
            antialiasing: true
            color: "black"
        }
    }
}
