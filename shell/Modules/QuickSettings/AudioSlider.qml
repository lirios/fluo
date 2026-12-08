// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import QtQuick.Layouts
import Fluid as MD

// Volume and mute of a PipeWire node, which the caller must track
RowLayout {
    id: root

    required property var node
    required property string iconName
    property bool hasDetails: false

    signal detailsRequested

    MD.IconButton {
        type: MD.IconButton.Type.Standard
        text: root.node?.audio?.muted ? qsTr("Unmute") : qsTr("Mute")
        icon.name: root.iconName
        onClicked: {
            if (root.node?.audio)
                root.node.audio.muted = !root.node.audio.muted;
        }
    }

    MD.Slider {
        Layout.fillWidth: true
        value: root.node?.audio?.volume ?? 0
        Accessible.name: qsTr("Volume")
        valueIndicatorText: Math.round(value * 100) + "%"
        onMoved: {
            if (!root.node?.audio)
                return;
            root.node.audio.muted = false;
            root.node.audio.volume = value;
        }
    }

    MD.IconButton {
        type: MD.IconButton.Type.Standard
        text: qsTr("Audio settings")
        icon.name: MD.Symbols.chevronRight
        visible: root.hasDetails
        onClicked: root.detailsRequested()
    }
}
