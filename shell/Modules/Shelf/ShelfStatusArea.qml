// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import QtQuick.Layouts
import Quickshell
import Quickshell.Networking
import Quickshell.Services.Pipewire
import Quickshell.Services.SystemTray
import Quickshell.Services.UPower
import Quickshell.Widgets
import Fluid as MD

import qs.Theme

MD.ElevationRectangle {
    id: root

    property MD.typescale typescale: MD.Tokens.typescale.labelLarge

    readonly property var wifiDevice: Networking.devices.values.find(d => d.type === DeviceType.Wifi)
    readonly property var wifiNetwork: wifiDevice?.networks.values.find(n => n.connected) ?? null
    readonly property var battery: UPower.displayDevice
    readonly property var sink: Pipewire.defaultAudioSink

    function audioIcon(): string {
        if (!sink?.audio || sink.audio.muted || sink.audio.volume === 0)
            return MD.Symbols.volumeOff;
        if (sink.audio.volume < 0.5)
            return MD.Symbols.volumeDown;
        return MD.Symbols.volumeUp;
    }

    function wifiIcon(): string {
        if (!Networking.wifiEnabled || !wifiNetwork)
            return MD.Symbols.wifiOff;
        const strength = wifiNetwork.signalStrength;
        if (strength > 0.66)
            return MD.Symbols.wifi;
        if (strength > 0.33)
            return MD.Symbols.wifi2Bar;
        return MD.Symbols.wifi1Bar;
    }

    function batteryIcon(): string {
        if (battery.state === UPowerDeviceState.FullyCharged)
            return MD.Symbols.batteryFull;
        const percentage = battery.percentage * 100;
        if (battery.state === UPowerDeviceState.Charging) {
            if (percentage >= 95)
                return MD.Symbols.batteryChargingFull;
            if (percentage >= 85)
                return MD.Symbols.batteryCharging90;
            if (percentage >= 70)
                return MD.Symbols.batteryCharging80;
            if (percentage >= 55)
                return MD.Symbols.batteryCharging60;
            if (percentage >= 40)
                return MD.Symbols.batteryCharging50;
            if (percentage >= 25)
                return MD.Symbols.batteryCharging30;
            return MD.Symbols.batteryCharging20;
        }
        if (percentage < 10)
            return MD.Symbols.batteryAlert;
        return [MD.Symbols.battery0Bar, MD.Symbols.battery1Bar, MD.Symbols.battery2Bar, MD.Symbols.battery3Bar, MD.Symbols.battery4Bar, MD.Symbols.battery5Bar, MD.Symbols.battery6Bar][Math.min(6, Math.floor(percentage / (100 / 7)))];
    }

    implicitWidth: layout.implicitWidth + (radius * 2)
    implicitHeight: 40
    radius: height / 2
    color: MD.Style.primaryColor
    elevation: MD.Tokens.menu.containerElevation

    SystemClock {
        id: clock

        precision: SystemClock.Minutes
    }

    PwObjectTracker {
        objects: [root.sink]
    }

    RowLayout {
        id: layout

        anchors.fill: parent
        anchors.leftMargin: parent.radius
        anchors.rightMargin: parent.radius
        spacing: 8

        // Tray icons
        Repeater {
            model: SystemTray.items

            delegate: Item {
                id: trayItem

                required property SystemTrayItem modelData

                implicitWidth: Theme.statusAreaIconSize
                implicitHeight: Theme.statusAreaIconSize

                IconImage {
                    anchors.fill: parent
                    implicitSize: Theme.statusAreaIconSize
                    source: trayItem.modelData.icon
                    asynchronous: true
                }

                QsMenuAnchor {
                    id: menuAnchor

                    menu: trayItem.modelData.menu
                    anchor.item: trayItem
                    anchor.edges: Edges.Top
                    anchor.gravity: Edges.Top
                }

                MouseArea {
                    anchors.fill: parent
                    acceptedButtons: Qt.LeftButton | Qt.MiddleButton | Qt.RightButton
                    onClicked: mouse => {
                        if (mouse.button === Qt.MiddleButton) {
                            trayItem.modelData.secondaryActivate();
                        } else if (mouse.button === Qt.RightButton || trayItem.modelData.onlyMenu) {
                            if (trayItem.modelData.hasMenu)
                                menuAnchor.open();
                        } else {
                            trayItem.modelData.activate();
                        }
                    }
                }
            }
        }

        // Audio
        ShelfIndicator {
            Layout.alignment: Qt.AlignVCenter

            typescale: root.typescale
            iconName: root.audioIcon()
            color: MD.Style.onPrimaryColor
            visible: root.sink !== null
        }

        // Wi-Fi
        ShelfIndicator {
            Layout.alignment: Qt.AlignVCenter

            typescale: root.typescale
            iconName: root.wifiIcon()
            color: MD.Style.onPrimaryColor
            visible: root.wifiDevice !== undefined
        }

        // Battery
        ShelfIndicator {
            Layout.alignment: Qt.AlignVCenter

            typescale: root.typescale
            iconName: root.batteryIcon()
            text: Math.round(root.battery.percentage * 100) + "%"
            color: MD.Style.onPrimaryColor
            visible: root.battery.isPresent
        }

        // Clock
        MD.Label {
            Layout.alignment: Qt.AlignVCenter

            typescale: root.typescale
            text: Qt.formatDateTime(clock.date, "HH:mm")
            color: MD.Style.onPrimaryColor
        }
    }
}
