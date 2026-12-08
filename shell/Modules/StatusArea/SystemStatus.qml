// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

pragma Singleton

import QtQuick
import Quickshell
import Quickshell.Bluetooth
import Quickshell.Networking
import Quickshell.Services.Pipewire
import Quickshell.Services.UPower
import Fluid as MD

// State of the system, shared by the status area of every screen
Singleton {
    id: root

    readonly property var wifiDevice: Networking.devices.values.find(d => d.type === DeviceType.Wifi) ?? null
    readonly property var wifiNetwork: wifiDevice?.networks.values.find(n => n.connected) ?? null
    readonly property bool wired: Networking.devices.values.some(d => d.type === DeviceType.Wired && d.connected)
    readonly property var bluetoothAdapter: Bluetooth.defaultAdapter
    readonly property var bluetoothDevices: bluetoothAdapter?.devices.values.filter(d => d.connected) ?? []
    readonly property var battery: UPower.displayDevice
    readonly property var sink: Pipewire.defaultAudioSink
    readonly property var source: Pipewire.defaultAudioSource

    function audioIcon(): string {
        if (!sink?.audio || sink.audio.muted || sink.audio.volume === 0)
            return MD.Symbols.volumeOff;
        if (sink.audio.volume < 0.5)
            return MD.Symbols.volumeDown;
        return MD.Symbols.volumeUp;
    }

    function signalIcon(strength: real): string {
        if (strength > 0.66)
            return MD.Symbols.wifi;
        if (strength > 0.33)
            return MD.Symbols.wifi2Bar;
        return MD.Symbols.wifi1Bar;
    }

    function wifiIcon(): string {
        if (!Networking.wifiEnabled || !wifiNetwork)
            return MD.Symbols.wifiOff;
        return signalIcon(wifiNetwork.signalStrength);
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

    // Charge and, when known, how long until empty or full
    function batteryText(): string {
        const percentage = Math.round(battery.percentage * 100) + "%";
        const charging = battery.state === UPowerDeviceState.Charging;
        const seconds = charging ? battery.timeToFull : battery.timeToEmpty;
        if (seconds <= 0)
            return percentage;

        const minutes = Math.round(seconds / 60);
        const time = minutes < 60 ? qsTr("%1 min").arg(minutes) : qsTr("%1 h %2 min").arg(Math.floor(minutes / 60)).arg(minutes % 60);
        return percentage + " · " + (charging ? qsTr("%1 until full").arg(time) : qsTr("%1 left").arg(time));
    }

    PwObjectTracker {
        objects: [root.sink, root.source]
    }
}
