// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import QtQuick.Templates as T
import Quickshell.Widgets
import Fluid as MD

import qs.Theme

T.ItemDelegate {
    id: control

    property alias iconSource: iconImage.source

    // Marks the application as having open windows, one of them focused or
    // all of them minimized
    property bool running: false
    property bool active: false
    property bool minimized: false

    signal middleClicked

    padding: MD.Tokens.measurement.space100
    hoverEnabled: true
    focusPolicy: Qt.NoFocus

    Accessible.name: text
    Accessible.description: {
        if (!running)
            return "";
        if (minimized)
            return qsTr("Minimized");
        return active ? qsTr("Focused") : qsTr("Running");
    }

    // AbstractButton only accepts the left button, so middle clicks are
    // received by a plain child item instead
    MouseArea {
        anchors.fill: parent
        acceptedButtons: Qt.MiddleButton
        onClicked: control.middleClicked()
    }

    background: Rectangle {
        radius: MD.Tokens.measurement.space200
        color: control.highlighted ? MD.Color.transparent(MD.Style.onSurfaceColor, 0.08) : "transparent"

        MD.Ripple {
            anchors.fill: parent

            topLeftRadius: parent.radius
            topRightRadius: parent.radius
            bottomLeftRadius: parent.radius
            bottomRightRadius: parent.radius

            pressed: control.pressed
            pressX: control.pressX
            pressY: control.pressY

            stateOpacity: control.pressed ? MD.Tokens.iconButton.pressedStateLayerOpacity : control.hovered ? MD.Tokens.iconButton.hoverStateLayerOpacity : 0
            color: MD.Style.onSurfaceColor
        }
    }

    contentItem: Column {
        spacing: MD.Tokens.measurement.space100

        IconImage {
            id: iconImage

            anchors.horizontalCenter: parent.horizontalCenter

            asynchronous: true
            implicitSize: Theme.launcherIconSize
        }

        MD.Label {
            width: parent.width
            text: control.text
            horizontalAlignment: Text.AlignHCenter
            elide: Text.ElideRight
            maximumLineCount: 1
            Accessible.ignored: true

            // Running indicator: it stretches and takes the accent color when
            // the application has focus, and shrinks to a dot when all of its
            // windows are minimized. It sits below the label without taking
            // part in the layout, so nothing moves with it.
            Rectangle {
                objectName: "runningIndicator"
                anchors.horizontalCenter: parent.horizontalCenter
                anchors.top: parent.bottom
                anchors.topMargin: MD.Tokens.measurement.space50
                width: {
                    if (control.minimized)
                        return height;
                    return control.active ? Theme.launcherIconSize * 2 / 3 : Theme.launcherIconSize / 3;
                }
                height: MD.Tokens.measurement.space50
                radius: height / 2
                color: control.active && !control.minimized ? MD.Style.primaryColor : MD.Style.onSurfaceVariantColor
                opacity: control.running ? 1 : 0

                Behavior on opacity {
                    NumberAnimation {
                        duration: MD.Tokens.motion.duration.medium1
                    }
                }

                Behavior on width {
                    NumberAnimation {
                        duration: MD.Tokens.motion.duration.medium1
                    }
                }

                Behavior on color {
                    ColorAnimation {
                        duration: MD.Tokens.motion.duration.medium1
                    }
                }
            }
        }
    }
}
