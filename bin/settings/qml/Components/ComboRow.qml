// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Layouts
import Fluid as MD

// A setting that is one of a few values, picked from a combo box
MD.ListItem {
    id: row

    // Objects with a value and a text
    property var options: []
    property int value

    // Whether the combo box goes below the label, as it does where the longer
    // options would not fit beside it
    property bool stacked: width < 520

    signal chosen(int value)

    width: parent?.width ?? 0
    segmented: true
    // The combo box takes the input, not the row
    focusPolicy: Qt.NoFocus
    hoverEnabled: false

    // Beside the label, or below it
    contentItem: GridLayout {
        columns: row.stacked ? 1 : 2
        columnSpacing: 12
        rowSpacing: 8

        MD.Label {
            Layout.fillWidth: true
            text: row.text
            typescale: MD.Tokens.typescale.bodyLarge
            color: MD.Style.onSurfaceColor
            wrapMode: Text.WordWrap
        }

        MD.ExposedDropdownMenu {
            id: combo

            Layout.fillWidth: parent.columns === 1
            Layout.preferredWidth: 300
            model: row.options
            textRole: "text"
            currentIndex: row.options.findIndex(option => option.value === row.value)
            Accessible.name: row.text
            // The field scrolls to the end of an option that does not fit
            onDisplayTextChanged: Qt.callLater(() => combo.contentItem.cursorPosition = 0)
            onActivated: index => {
                row.chosen(row.options[index].value);
                // Shows the setting, even if it was not stored
                combo.currentIndex = Qt.binding(() => row.options.findIndex(option => option.value === row.value));
            }
        }
    }
}
