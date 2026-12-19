<!--
SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
SPDX-License-Identifier: CC0-1.0
-->

# Media players

Quick settings and the [media keys](keybindings.md) control media players over
MPRIS, through `Quickshell.Services.Mpris`.

The card in quick settings shows the album art, the title and the artist of one
player, with buttons for the previous track, play or pause, and the next track.
When there are more players, a dot for each lets you choose another.

## Which player

`ActivePlayer`, in `shell/Modules/Media/`, has the one that the card and the
media keys act on:

1. The one last chosen with a dot, or last to start playing.
2. When that one is gone, one that is playing, or else the first one.

Pausing a player leaves it in place, so that the play key resumes the same one.

`playerctld` is left out, as it stands in for another player that is listed
already.
