// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import Fluid as MD

// Rows that belong together: segmented list items, of which the first and the
// last that show round the corners of the group
Column {
    id: group

    property string title
    default property alias rows: body.data
    // Between rows that are not list items, which leave their own gap
    property alias rowSpacing: body.spacing

    function updateRows() {
        const shown = [];
        for (let i = 0; i < body.children.length; ++i) {
            const row = body.children[i];
            if (row.visible && row.first !== undefined)
                shown.push(row);
        }
        for (let i = 0; i < shown.length; ++i) {
            shown[i].first = i === 0;
            shown[i].last = i === shown.length - 1;
        }
    }

    spacing: 8

    MD.Label {
        x: 16
        width: group.width - 32
        visible: group.title !== ""
        text: group.title
        typescale: MD.Tokens.typescale.titleSmall
        color: MD.Style.primaryColor
        wrapMode: Text.WordWrap
    }

    Column {
        id: body

        width: group.width
        onPositioningComplete: group.updateRows()
    }
}
