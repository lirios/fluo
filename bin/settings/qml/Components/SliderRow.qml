// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import QtQuick.Layouts
import Fluid as MD

// A setting in a range
MD.ListItem {
    id: row

    property real value
    property real from: 0
    property real to: 1
    property real stepSize: 0
    // The value shown while dragging
    property var format: value => Math.round(value)

    signal moved(real value)

    width: parent?.width ?? 0
    segmented: true
    // The slider takes the input, not the row
    focusPolicy: Qt.NoFocus
    hoverEnabled: false

    contentItem: ColumnLayout {
        spacing: 4

        MD.Label {
            Layout.fillWidth: true
            text: row.text
            typescale: MD.Tokens.typescale.bodyLarge
            color: MD.Style.onSurfaceColor
            elide: Text.ElideRight
        }

        MD.Slider {
            id: slider

            Layout.fillWidth: true
            from: row.from
            to: row.to
            stepSize: row.stepSize
            tickVisibilityMode: MD.Slider.TickVisibilityMode.Hidden
            value: row.value
            valueIndicatorText: row.format(value)
            Accessible.name: row.text
            onMoved: row.moved(value)
        }
    }
}
