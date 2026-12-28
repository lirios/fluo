// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import QtQuick.Effects
import QtQuick.Layouts
import Quickshell
import Quickshell.Wayland
import Quickshell.Widgets
import Fluid as MD

// Material 3 dialog that covers every screen with a scrim, blocking input to
// everything below it and holding the keyboard until it is closed.
// Show it with open(). The windows stay mapped while the dialog is closed.
// Only one dialog can be open at a time, unless the open one yields.
Scope {
    id: dialog

    // What the user can do to close the dialog, besides using its actions,
    // with the flags of ClosePolicy. Outside means on the scrim of any screen.
    property int closePolicy: ClosePolicy.CloseOnPressOutside | ClosePolicy.CloseOnEscape

    // Screen the dialog is shown on, the others only get the scrim. It is
    // chosen when the dialog opens.
    readonly property ShellScreen screen: ActiveScreen.present(_chosenScreen)

    property ShellScreen _chosenScreen: null

    // Title and text are shown as plain text
    property string title
    property string text

    // Icon shown above the title, drawn in one color as symbolic icons are
    property url iconSource

    // Material Symbol shown above the title, instead of an icon
    property string symbol

    readonly property bool _hasIcon: iconSource.toString() !== "" || symbol !== ""

    // Whether another dialog may take the place of this one, closing it
    property bool yields: false

    // Buttons shown at the bottom right, usually of type MD.Button.Text
    property alias actions: actionsRow.data

    // Additional content shown between the text and the actions
    default property alias contentData: content.data

    readonly property bool opened: _opened

    property bool _opened: false

    // The user closed it as closePolicy allows, rather than with an action
    signal dismissed

    // Opens on the given screen, or else on the one the user is at. Returns
    // false, without opening, if another dialog is open and does not yield.
    function open(where = null) {
        const current = ModalState.current;
        if (current && current !== dialog) {
            if (!current.yields) {
                console.warn("Cannot open modal dialog", title, "while", current.title, "is open");
                return false;
            }
            current.close();
        }
        // A popup would stay below the scrim, holding the input
        PopupState.close();
        ModalState.current = dialog;
        if (!_opened)
            _chosenScreen = where ?? ActiveScreen.screen;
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
        if (opened && closePolicy & policy) {
            close();
            dismissed();
        }
    }

    Component.onDestruction: _release()

    ModalScrim {
        id: window

        screen: dialog.screen
        shown: dialog.opened
        // Given up as soon as the dialog starts closing
        WlrLayershell.keyboardFocus: dialog.opened ? WlrKeyboardFocus.Exclusive : WlrKeyboardFocus.None

        onEscapePressed: dialog._closeIf(ClosePolicy.CloseOnEscape)
        onScrimPressed: dialog._closeIf(ClosePolicy.CloseOnPressOutside)
        onScrimReleased: (x, y) => {
            if (!card.contains(card.mapFromItem(null, x, y)))
                dialog._closeIf(ClosePolicy.CloseOnReleaseOutside);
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

                IconImage {
                    Layout.alignment: Qt.AlignHCenter

                    implicitSize: MD.Tokens.measurement.space300
                    source: dialog.iconSource
                    visible: dialog.iconSource.toString() !== ""

                    // Symbolic icons are drawn in one dark color
                    layer.enabled: visible
                    layer.effect: MultiEffect {
                        brightness: 1.0
                        colorization: 1.0
                        colorizationColor: MD.Style.secondaryColor
                    }
                }

                MD.Symbol {
                    Layout.alignment: Qt.AlignHCenter

                    name: dialog.symbol
                    color: MD.Style.secondaryColor
                    visible: dialog.symbol !== ""
                }

                MD.Label {
                    Layout.fillWidth: true

                    text: dialog.title
                    textFormat: Text.PlainText
                    typescale: MD.Tokens.typescale.headlineSmall
                    horizontalAlignment: dialog._hasIcon ? Text.AlignHCenter : Text.AlignLeft
                    wrapMode: MD.Label.Wrap
                    // A long one would push the actions off the screen
                    maximumLineCount: 3
                    visible: text !== ""
                }

                MD.Label {
                    Layout.fillWidth: true

                    text: dialog.text
                    textFormat: Text.PlainText
                    maximumLineCount: 8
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

            onScrimPressed: dialog._closeIf(ClosePolicy.CloseOnPressOutside)
            onScrimReleased: dialog._closeIf(ClosePolicy.CloseOnReleaseOutside)
        }
    }
}
