// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import QtQuick.Layouts
import Quickshell
import Quickshell.Wayland
import Fluid as MD

// Material 3 dialog that covers every screen with a scrim, blocking input to
// everything below it and holding the keyboard until it is closed.
// Show it with open(). The windows stay mapped while the dialog is closed, and
// instances must not be destroyed: the compositor disconnects the shell when a
// layer surface goes away.
// Only one dialog can be open at a time.
Scope {
    id: dialog

    // Flags that can be combined, named after the ones of Qt Quick's Popup.
    // Outside means on the scrim of any screen.
    enum ClosePolicy {
        NoAutoClose = 0,
        CloseOnPressOutside = 1,
        CloseOnReleaseOutside = 2,
        CloseOnEscape = 4
    }

    // What the user can do to close the dialog, besides using its actions
    property int closePolicy: ModalDialog.CloseOnPressOutside | ModalDialog.CloseOnEscape

    // Screen the dialog is shown on, the others only get the scrim
    property ShellScreen screen: Quickshell.screens[0] ?? null

    property string title
    property string text

    // Buttons shown at the bottom right, usually of type MD.Button.Text
    property alias actions: actionsRow.data

    // Additional content shown between the text and the actions
    default property alias contentData: content.data

    readonly property bool opened: _opened

    property bool _opened: false

    // Returns false, without opening, if another dialog is already open
    function open() {
        if (ModalState.current && ModalState.current !== dialog) {
            console.warn("Cannot open modal dialog", title, "while", ModalState.current.title, "is open");
            return false;
        }
        ModalState.current = dialog;
        _opened = true;
        return true;
    }

    function close() {
        _opened = false;
        _release();
    }

    function _release() {
        if (ModalState.current === dialog)
            ModalState.current = null;
    }

    function _closeIf(policy) {
        if (closePolicy & policy)
            close();
    }

    Component.onDestruction: _release()

    ModalScrim {
        id: window

        screen: dialog.screen
        shown: dialog.opened
        // Given up as soon as the dialog starts closing
        WlrLayershell.keyboardFocus: dialog.opened ? WlrKeyboardFocus.Exclusive : WlrKeyboardFocus.None

        onEscapePressed: dialog._closeIf(ModalDialog.CloseOnEscape)
        onScrimPressed: dialog._closeIf(ModalDialog.CloseOnPressOutside)
        onScrimReleased: (x, y) => {
            if (!card.contains(card.mapFromItem(null, x, y)))
                dialog._closeIf(ModalDialog.CloseOnReleaseOutside);
        }

        MD.ElevationRectangle {
            id: card

            anchors.centerIn: parent
            // Material 3 dialogs are between 280 and 560 pixels wide
            width: Math.min(parent.width - MD.Tokens.measurement.space600, Math.max(280, Math.min(560, column.implicitWidth + MD.Tokens.measurement.space300 * 2)))
            height: column.implicitHeight + MD.Tokens.measurement.space300 * 2
            radius: MD.Tokens.dialog.containerShape.topLeft
            color: MD.Style.surfaceContainerHighColor
            elevation: MD.Tokens.dialog.containerElevation
            scale: dialog.opened ? 1 : 0.9

            Accessible.role: Accessible.Dialog
            Accessible.name: dialog.title
            Accessible.ignored: false

            Behavior on scale {
                NumberAnimation {
                    duration: MD.Tokens.motion.animation.expressiveFastSpatial.duration
                    easing.type: Easing.BezierSpline
                    easing.bezierCurve: MD.Tokens.motion.animation.expressiveFastSpatial.bezierCurve
                }
            }

            // Keeps presses on the dialog from reaching the scrim
            MouseArea {
                anchors.fill: parent
                acceptedButtons: Qt.AllButtons
            }

            ColumnLayout {
                id: column

                anchors.fill: parent
                anchors.margins: MD.Tokens.measurement.space300
                spacing: MD.Tokens.measurement.space200

                MD.Label {
                    Layout.fillWidth: true

                    text: dialog.title
                    typescale: MD.Tokens.typescale.headlineSmall
                    wrapMode: MD.Label.Wrap
                    visible: text !== ""
                }

                MD.Label {
                    Layout.fillWidth: true

                    text: dialog.text
                    typescale: MD.Tokens.typescale.bodyMedium
                    color: MD.Style.onSurfaceVariantColor
                    wrapMode: MD.Label.Wrap
                    visible: text !== ""
                }

                ColumnLayout {
                    id: content

                    Layout.fillWidth: true

                    spacing: MD.Tokens.measurement.space200
                    visible: children.length > 0
                }

                RowLayout {
                    id: actionsRow

                    Layout.alignment: Qt.AlignRight
                    Layout.topMargin: MD.Tokens.measurement.space100

                    spacing: MD.Tokens.measurement.space100
                }
            }
        }
    }

    Variants {
        model: Quickshell.screens.filter(screen => screen !== window.screen)

        ModalScrim {
            required property ShellScreen modelData

            screen: modelData
            shown: dialog.opened

            onScrimPressed: dialog._closeIf(ModalDialog.CloseOnPressOutside)
            onScrimReleased: dialog._closeIf(ModalDialog.CloseOnReleaseOutside)
        }
    }
}
