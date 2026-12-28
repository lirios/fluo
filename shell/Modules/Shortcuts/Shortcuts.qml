// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import Quickshell
import Fluo.Compositor
import Fluo.Services.Computer

import qs.Components
import qs.Modules.Lock
import qs.Modules.Media
import qs.Modules.Osd
import qs.Modules.Power
import qs.Modules.StatusArea

// What the shell does for the shortcuts that the compositor tells it about.
// The main menu is opened by the shelf, which has it.
Scope {
    id: shortcuts

    readonly property real volumeStep: 0.05

    // Returns whether there is room to go on in the same direction
    function changeVolume(direction: int): bool {
        const audio = SystemStatus.sink?.audio;
        if (!audio)
            return false;
        if (direction > 0)
            audio.muted = false;
        // A volume raised past 100% elsewhere is not brought down by going up
        const limit = Math.max(1, audio.volume);
        const volume = Math.max(0, Math.min(limit, audio.volume + direction * volumeStep));
        audio.volume = volume;
        OsdState.showVolume(volume, direction < 0 && audio.muted);
        return volume > 0 && volume < limit;
    }

    function toggleMute() {
        const audio = SystemStatus.sink?.audio;
        if (!audio)
            return;
        const muted = !audio.muted;
        audio.muted = muted;
        OsdState.showVolume(audio.volume, muted);
    }

    // Changes the volume now, and again for as long as the key is held: the
    // compositor does not repeat it
    function startVolume(direction: int) {
        repeatTimer.stop();
        if (!changeVolume(direction))
            return;
        repeatTimer.direction = direction;
        repeatTimer.interval = 400;
        repeatTimer.start();
    }

    function press(name: string) {
        const player = ActivePlayer.player;

        switch (name) {
        case "lock-screen":
            LockScreenState.lock();
            break;
        case "power-off":
            if (Computer.canPowerOff)
                PowerState.request(PowerActions.shutDown, ActiveScreen.screen);
            break;
        case "volume-mute":
            toggleMute();
            break;
        case "volume-up":
            startVolume(1);
            break;
        case "volume-down":
            startVolume(-1);
            break;
        case "media-play":
            if (player?.canTogglePlaying)
                player.togglePlaying();
            break;
        case "media-previous":
            if (player?.canGoPrevious)
                player.previous();
            break;
        case "media-next":
            if (player?.canGoNext)
                player.next();
            break;
        }
    }

    Timer {
        id: repeatTimer

        property int direction

        repeat: true
        onTriggered: {
            interval = 100;
            if (!shortcuts.changeVolume(direction))
                stop();
        }
    }

    Connections {
        target: Compositor

        function onBrightnessKeyPressed(value: real) {
            OsdState.showBrightness(value);
        }

        function onShortcut(name: string, pressed: bool, time: int) {
            if (pressed)
                shortcuts.press(name);
            else if (name === (repeatTimer.direction > 0 ? "volume-up" : "volume-down"))
                repeatTimer.stop();
        }
    }
}
