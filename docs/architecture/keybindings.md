<!--
SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
SPDX-License-Identifier: CC0-1.0
-->

# Keybindings

The compositor owns every keyboard shortcut of the desktop. The shell restarts,
and a key press must not depend on it being there to be understood. The
compositor acts on window shortcuts by itself, and tells the shell the name of
the others, through [the shell link](shell-link.md).

## Default shortcuts

| Keys | Action |
| --- | --- |
| Alt+Tab or Super+Tab (with Shift to go back) | Switch windows |
| Alt+F4 or Super+Q | Close |
| Super+Up | Maximize |
| Super+M or Alt+F10 | Maximize or restore |
| Super+Down or Alt+F5 | Leave fullscreen, restore, or minimize |
| Super+Left, Super+Right | Tile to half the screen |
| Super+F | Fullscreen |
| Super+H | Minimize |
| Super+Space or Launchpad | Main menu |
| Super+L | Lock the screen |
| Ctrl+Alt+Delete | Power off, after asking |
| Volume and media keys | Volume and media players |
| Super+Escape | Restore the shortcuts that an application [inhibits](compositor.md#shortcuts-of-applications) |
| Ctrl+Alt+Backspace | End the session at once |

All but Ctrl+Alt+Backspace can be changed in the settings. When Fluo runs
nested, the host desktop may keep some of these shortcuts for itself.

## Settings

The schema is `io.liri.fluo.keybindings`
(`data/settings/io.liri.fluo.keybindings.settei.xml`). Each key is an action,
and its value the list of triggers that fire it. An empty list unbinds it.

A trigger is modifiers (`Super`, `Ctrl`, `Alt`, `Shift`) and one XKB keysym
name, joined by `+`, such as `Super+Tab`. Names are case-sensitive, so letters
are lowercase. The modifiers held have to be exactly those of the trigger.
Caps Lock and Num Lock do not count.

`bin/compositor/src/keybindings.rs` reads the settings when the compositor
starts, and again when they change. The schemas must be installed: the defaults
are only there. Without them it says so, and only the
[hardwired keys](#hardwired-keys) work.

- What the user chose comes first, so that it beats the default of another
  key, which loses that trigger.
- A key with a value that is not a trigger, or that the user already gave to
  another key, keeps its default.

## What is implemented

The schema also has keys that nothing implements yet, such as those for
workspaces and screenshots. They are not grabbed: their triggers reach
applications.

| Keys | Acted on by |
| --- | --- |
| `switch-windows`, `switch-windows-backward`, `close`, `toggle-maximized`, `toggle-fullscreen`, `maximize`, `unmaximize`, `minimize`, `tile-left`, `tile-right`, `restore-shortcuts` | The compositor |
| `main-menu`, `lock-screen`, `power-off`, `volume-mute`, `volume-up`, `volume-down`, `media-play`, `media-previous`, `media-next` | The shell |

The volume and brightness keys show the [on-screen display](osd.md).

To add one, list it in `BINDINGS` in `keybindings.rs`, with what acts on it.

- **The shell's shortcuts** are not grabbed while no shell is bound, so that
  applications get them.
- **A window switch** lasts while a modifier of the shortcut that started it is
  held, other than Shift. Without one, it ends at once.
- **`unmaximize`** goes down one step at a time: it leaves fullscreen, then
  restores a maximized or tiled window, then minimizes.

## Mac keys

The kernel's `hid-apple` driver turns the top row of Apple keyboards into
these keys. Depending on its `fnmode` parameter and the keyboard, they need Fn.

| Key | Trigger | Default for |
| --- | --- | --- |
| Brightness, on F1 and F2 | `XF86MonBrightnessDown`, `XF86MonBrightnessUp` | [Hardwired](#hardwired-keys), not a setting |
| F13, where Print Screen usually is | `XF86Tools` | `screenshot`, which nothing implements yet |
| "Selective screenshot", on other keyboards | `XF86SelectiveScreenshot` | `area-screenshot`, which nothing implements yet |
| Mission Control | `XF86LaunchA` | `present-windows`, which nothing implements yet |
| Launchpad | `XF86LaunchB` | `main-menu` |
| "All applications", on other keyboards | `XF86AppSelect` | `main-menu` |

Magic Keyboards from 2021 have no Launchpad key: the one in its place is
Spotlight, `XF86Search`, which is not bound. Their Do Not Disturb key sends the
kernel's sleep key, so it suspends the system (see
[hardwired keys](#hardwired-keys)).

## Hardwired keys

These are not settings, so that they cannot be lost:

- **Ctrl+Alt+BackSpace** ends the compositor, and with it the session, even on
  the lock screen. Unsaved work is lost.
- **Ctrl+Alt+F1 to F12** switch consoles.
- **Brightness keys** change the backlight.
- **Power, suspend and hibernate keys**: see
  [the compositor](compositor.md#power-keys-and-the-lid-switch).

## Current limits

- **An application can inhibit** all but the hardwired keys and
  `restore-shortcuts`: see [the compositor](compositor.md#shortcuts-of-applications).
- **Nothing on the lock screen**, or while a dialog of the shell or another
  exclusive layer surface has the keyboard: it gets every key but the
  hardwired ones. So the volume and media keys do nothing for Fluo there.
- **No main menu over a fullscreen window**, which would cover it.
- **Layouts that shift the digits**, such as AZERTY, do not fire triggers with
  a digit. Triggers are matched against the key without Shift, from a Latin
  layout when there is one.
- **No shortcuts of applications**: the GlobalShortcuts portal is not
  implemented.
