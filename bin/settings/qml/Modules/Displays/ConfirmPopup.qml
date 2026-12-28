// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import QtQuick.Layouts
import QtQuick.Templates as T
import Fluid as MD
import Fluo.Services.Screens

// Asks whether to keep what was applied. Without an answer, as when nothing can
// be seen, the screens go back to how they were.
T.Popup {
    id: popup

    parent: T.Overlay.overlay
    x: Math.round((parent.width - width) / 2)
    y: Math.round((parent.height - height) / 2)
    // Material 3 dialogs are between 280 and 560 pixels wide
    width: Math.min(parent.width - 48, 400)
    height: implicitHeight
    implicitHeight: contentItem.implicitHeight + topPadding + bottomPadding
    padding: MD.Tokens.measurement.space300
    modal: true
    focus: true
    // Only an answer or the time closes it
    closePolicy: T.Popup.NoAutoClose
    visible: Screens.confirming

    // Enter keeps the settings, unless the user goes to the other button
    onOpened: keepButton.forceActiveFocus()

    T.Overlay.modal: Rectangle {
        color: Qt.alpha(MD.Style.scrimColor, 0.32)
    }

    background: MD.ElevationRectangle {
        radius: MD.Tokens.dialog.containerShape.topLeft
        color: MD.Style.surfaceContainerHighColor
        elevation: MD.Tokens.dialog.containerElevation
    }

    contentItem: ColumnLayout {
        spacing: MD.Tokens.measurement.space200

        Accessible.role: Accessible.Dialog
        Accessible.name: title.text
        // Not every platform has buttons pressed with Enter. A key that is still
        // down from Apply is no answer.
        Keys.onPressed: event => {
            if ((event.key === Qt.Key_Return || event.key === Qt.Key_Enter) && !event.isAutoRepeat) {
                event.accepted = true;
                if (revertButton.activeFocus)
                    Screens.revert();
                else
                    Screens.keep();
            }
        }
        // The shortcuts of the window do not work below a modal popup
        Keys.onEscapePressed: Screens.revert()
        Keys.onBackPressed: Screens.revert()

        MD.Label {
            id: title

            Layout.fillWidth: true
            text: qsTr("Keep these settings?")
            typescale: MD.Tokens.typescale.headlineSmall
            wrapMode: Text.WordWrap
        }

        MD.Label {
            Layout.fillWidth: true
            text: qsTr("Seconds until the displays go back to the previous settings: %1").arg(Screens.secondsLeft)
            typescale: MD.Tokens.typescale.bodyMedium
            color: MD.Style.onSurfaceVariantColor
            wrapMode: Text.WordWrap
        }

        RowLayout {
            Layout.alignment: Qt.AlignRight
            Layout.topMargin: MD.Tokens.measurement.space100
            spacing: MD.Tokens.measurement.space100

            MD.Button {
                id: revertButton

                type: MD.Button.Type.Text
                text: qsTr("Revert")
                onClicked: Screens.revert()
            }

            MD.Button {
                id: keepButton

                type: MD.Button.Type.Text
                text: qsTr("Keep")
                onClicked: Screens.keep()
            }
        }
    }
}
