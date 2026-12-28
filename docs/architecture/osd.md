<!--
SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
SPDX-License-Identifier: CC0-1.0
-->

# On-screen display

The on-screen display (OSD), or system overlay, shows what a key just changed:
a card in the middle of [the screen the user is at](outputs.md#the-active-output) with a large Material Symbol over a progress
bar or a line of text. It takes the place of `OsdWindow` of Liri Shell, in
Material 3.

It is above everything, fullscreen windows included, takes no input, and fades
out 2.5 seconds after the last change. It follows the light or dark theme.

## What shows it

| Change | How the shell knows |
| --- | --- |
| Volume and mute keys | It changes the volume itself, on [a shortcut](keybindings.md) |
| Brightness keys | The compositor changes the backlight, and says so over [the shell link](shell-link.md#brightness) |

Changes made otherwise, such as with the sliders of quick settings, show
nothing.

## The shell

In `shell/Modules/Osd/`:

- `OsdState` is a singleton with what is shown, and for how long. Show
  something with `showVolume`, `showBrightness`, `showProgress` or `showText`.
- `Osd` is the window, an overlay layer surface that the compositor centers.
- `OsdCard` and `OsdProgressBar` draw it. Fluid has no progress indicator, so
  the bar is here.

## From other programs

The shell takes calls over Quickshell's IPC, with the name of a
[Material Symbol](https://fonts.google.com/icons) and either a percentage or a
text:

```sh
qs ipc -p /usr/local/share/fluo/shell call osd showProgress volume_up 60
qs ipc -p /usr/local/share/fluo/shell call osd showText keyboard Italian
```

This is also a way to work on how it looks without pressing keys.

## Current limits

- **One screen.** It stays on the one where it appeared until it is gone.
- **Not on the lock screen**, where the brightness keys still work.
- **Nothing for the microphone or the media keys.**
