// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

pragma Singleton

import QtQuick
import Quickshell
import Quickshell.Io
import Fluid as MD

// What the on-screen display shows, and for how long
Singleton {
    id: osdState

    // Time in milliseconds it stays on screen after the last change
    readonly property int timeout: 2500

    readonly property bool shown: hideTimer.running
    // Name of a Material Symbol
    property string iconName
    // Shown under the icon when there is no progress bar
    property string text
    property bool progressVisible: false
    // From 0 to 1
    property real value: 0

    function showProgress(iconName: string, value: real) {
        osdState.iconName = iconName;
        osdState.value = Math.max(0, Math.min(1, value));
        osdState.text = "";
        osdState.progressVisible = true;
        hideTimer.restart();
    }

    function showText(iconName: string, text: string) {
        osdState.iconName = iconName;
        osdState.text = text;
        osdState.progressVisible = false;
        hideTimer.restart();
    }

    // The volume of the default output, from 0 to 1 or more
    function showVolume(volume: real, muted: bool) {
        const level = muted ? 0 : volume;
        let icon = MD.Symbols.volumeUp;
        if (level === 0)
            icon = MD.Symbols.volumeOff;
        else if (level < 0.5)
            icon = MD.Symbols.volumeDown;
        showProgress(icon, level);
    }

    function showBrightness(brightness: real) {
        let icon = MD.Symbols.brightnessHigh;
        if (brightness < 1 / 3)
            icon = MD.Symbols.brightnessLow;
        else if (brightness < 2 / 3)
            icon = MD.Symbols.brightnessMedium;
        showProgress(icon, brightness);
    }

    Timer {
        id: hideTimer

        interval: osdState.timeout
    }

    // For scripts and other programs: qs ipc call osd showText <symbol> <text>
    IpcHandler {
        target: "osd"

        function showProgress(iconName: string, percent: int): void {
            osdState.showProgress(iconName, percent / 100);
        }

        function showText(iconName: string, text: string): void {
            osdState.showText(iconName, text);
        }
    }
}
