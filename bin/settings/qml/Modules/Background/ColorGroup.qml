// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Templates as T
import Fluid as MD
import io.liri.Fluo.Settings

// A color, picked from a few or typed
SettingsGroup {
    id: group

    property color value

    signal chosen(color value)

    rowSpacing: 8

    Flow {
        width: parent.width
        spacing: 8

        Repeater {
            model: ["#336688", "#334455", "#1b5e20", "#4a148c", "#b71c1c", "#e65100", "#263238", "#000000"]

            delegate: T.ItemDelegate {
                id: swatch

                required property string modelData
                readonly property color shade: modelData

                width: 48
                height: 48
                Accessible.name: modelData
                onClicked: group.chosen(shade)

                background: Rectangle {
                    radius: width / 2
                    color: swatch.shade
                    border.width: Qt.colorEqual(swatch.shade, group.value) || swatch.visualFocus ? 3 : 1
                    border.color: Qt.colorEqual(swatch.shade, group.value) || swatch.visualFocus ? MD.Style.primaryColor : MD.Style.outlineVariantColor
                }
            }
        }
    }

    MD.TextField {
        width: parent.width
        label: qsTr("Hexadecimal color")
        text: group.value.toString()
        validator: RegularExpressionValidator {
            regularExpression: /#[0-9a-fA-F]{6}/
        }
        onEditingFinished: {
            group.chosen(Qt.color(text));
            text = Qt.binding(() => group.value.toString());
        }
    }
}
