// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

pragma Singleton
pragma ComponentBehavior: Bound

import QtQml
import Quickshell
import Quickshell.Services.Mpris

// The media player that the controls and the media keys act on
Singleton {
    id: root

    readonly property var players: Mpris.players.values.filter(p => !root.isProxy(p))

    // The one last chosen, or last to start playing
    property MprisPlayer preferred: null

    // The preferred one, or else one that is playing, or else the first one
    readonly property var player: players.includes(preferred) ? preferred : players.find(p => p.isPlaying) ?? players[0] ?? null
    readonly property int index: players.indexOf(player)

    function select(index: int) {
        preferred = players[index] ?? null;
    }

    // playerctld stands in for another player, which would be listed twice
    function isProxy(player: MprisPlayer): bool {
        return player.dbusName.endsWith(".playerctld");
    }

    function follow(player: MprisPlayer) {
        if (player.isPlaying && !isProxy(player))
            preferred = player;
    }

    // Watches each player, from when it shows up, which it may do already
    // playing
    Instantiator {
        model: Mpris.players

        delegate: Connections {
            required property MprisPlayer modelData

            target: modelData

            function onIsPlayingChanged() {
                root.follow(modelData);
            }

            Component.onCompleted: root.follow(modelData)
        }
    }
}
