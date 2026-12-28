<!--
SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
SPDX-License-Identifier: CC0-1.0
-->

# Screens

How the compositor deals with several screens, in both backends: where they go,
which one the user is at, how other programs set them up, and how to simulate
them in windows. [The tty backend](tty-backend.md#screens) has how it finds and
drives the real ones.

`bin/compositor/src/outputs.rs` keeps the list of screens that are plugged in,
on or off. A backend changes the list and calls `Aurora::layout_screens`, which
makes everything else follow.

## Identity

A screen is told apart by its connector, such as `eDP-1`, which is the name of
its `wl_output`. It is always there, and no two screens have the same.

Make, model, serial number, physical size and preferred mode come from the
monitor's EDID, read with
[libdisplay-info](https://gitlab.freedesktop.org/emersion/libdisplay-info)
(`bin/compositor/src/edid.rs`). They describe the monitor to clients, and are
no key: an EDID may be missing or broken, and two monitors may have the same.
Without one, the make and model are `Unknown`. When the EDID behind a connector
changes, even while the system slept, that is one screen unplugged and another
plugged in.

## Layout

The desktop extends over all the screens. They go from left to right, aligned
at the top: the built-in panel first and then the others in the order of their
connectors, or in the order of [the file](#simulating-screens). A screen that
[was given a position](#setting-screens-up) stays there, and the others make
room for it.

When screens come, go or change:

- windows, minimized ones too, move along with their screen. Those of a screen
  that is gone go to the nearest one
- maximized, tiled and fullscreen windows take the size of their screen again
- the pointer moves along too, or to the nearest screen
- layer surfaces on a screen that is gone are closed
- the `wl_output` global of a screen that is gone is withdrawn at once and
  removed ten seconds later, so that clients racing with it don't get a
  protocol error

A window belongs to the screen that shows most of it. It is maximized, tiled
and made fullscreen there, unless a fullscreen request names another output,
and its popups stay there. It gets its frame callbacks from that screen only.

Every screen may have a task bar, and Fluo remembers where each of them shows a
window. A window is minimized into the icon on its own screen, and comes back
from there, even when it was the task bar of another screen that was clicked:
crossing over would split it between screens of different sizes and scales. It
only does when its own screen has no icon for it.

## The active output

The active output is the one the user interacted with last:

| What happens | The active output becomes |
| --- | --- |
| The pointer moves or a button is pressed | the one under the pointer |
| A finger touches down | the one touched |
| A window is chosen with the keyboard or in a task bar | the one of the window |
| The active output goes away | the one the pointer is on then |

At first it is the first one. An application that opens a window or asks for
fullscreen does not change it, and neither does a pointer that sits still.

These follow it:

- new windows. Dialogs go to their parent instead
- layer surfaces that name no output
- the keyboard, among several exclusive layer surfaces or lock surfaces
- the shell, which hears of it over [the shell link](shell-link.md#the-active-output),
  for what it only shows once

## The lock screen

Every output has a lock surface of its own. A lock is confirmed once all of
them have shown a frame without the session, or are off. The keyboard starts on
the active output's, and goes to another one that is clicked or touched, or
when its output goes away. A screen plugged in while locked is black until the
shell covers it.

## Setting screens up

The compositor implements `wlr-output-management-unstable-v1` version 4
(`bin/compositor/src/handlers/output_management.rs`), so that tools such as
[`wlr-randr`](https://gitlab.freedesktop.org/emersion/wlr-randr) and
[`kanshi`](https://gitlab.freedesktop.org/emersion/kanshi) can list the screens,
turn them on and off, and change their mode, position, transform and scale:

```sh
wlr-randr --output DP-1 --pos 0,0 --output eDP-1 --pos 2560,0 --scale 1.5
```

Every client may use it. What does not work leaves the screens as they were.
These are refused:

- turning every screen off
- scales below 0.25 or above 10
- adaptive sync
- on a console, a mode that the monitor does not list

Testing a configuration on a console checks the modes, and that there are
enough CRTCs, but does not ask the kernel.

### From the settings

The Displays module of [the settings application](settings.md) is such a client,
through `Fluo.Services.Screens` (`imports/screens/`), on top of `fluo-screens`
(`crates/screens/`). It has a Wayland connection of its own, as the other one
belongs to Qt, and works with any compositor that has the protocol.

**A draft.** What the user changes is only a draft until Apply, which sends all of
it at once. `layout.rs` keeps its screens together: no gaps and no overlaps, and
every one shares a part of an edge with another, because the pointer cannot cross
a gap or a corner. One that is moved goes to the nearest place like that, and lines
up with its neighbour if it nearly does. When a screen changes size, those on its
right and below follow. The draft is dropped when the screens change by themselves,
such as when one is plugged in.

**Confirming.** A setup that was applied has to be confirmed in 15 seconds, or the
screens go back to how they were, in case nothing can be seen anymore. They also do
when the application is closed before that. Enter keeps the setup, and Escape goes
back. The countdown is in `fluo-screens`, so
that it does not depend on the page. If a monitor is gone when the time is over, as
some are for a moment when their mode changes, going back waits for it.

Fluo remembers a setup when it is applied, and the one before again when that comes
back. The protocol has nothing for a setup on trial, so if the application crashes or
is killed during the countdown, the new setup stays.

**Orientation** is how the monitor was turned. The transform is that of the picture,
which goes the other way: a monitor turned right has `90`, which is counterclockwise.

### Which screen is which

While the Displays module is open and the settings are the active application,
each screen shows its name in its top left corner: the connector, with the
monitor below it as the module calls it. It takes no input. With only one screen
there is nothing to tell apart, and no label.

The shell draws the labels (`shell/Modules/ScreenLabels/`), and is asked for them
on the session bus. The bus name and the interface are
`io.liri.Fluo.ScreenLabels`, and the object is `/io/liri/Fluo/ScreenLabels`:

| Method | Meaning |
| --- | --- |
| `Show()` | Show the labels until the caller hides them, or leaves the bus |
| `Hide()` | The caller does not need them anymore |

They are shown while at least one program wants them. One that crashes leaves the
bus, so they never stay behind. Any program may call it: it carries no text, so
nobody can put words on the screens with it.

`fluo-screen-labels` (`crates/screen-labels/`) has both sides, and `Fluo.ScreenLabels`
(`imports/screen-labels/`) has them for QML: `ScreenLabels` for the shell, and
`ScreenLabelsRequest` for the settings, which asks again when the shell restarts.
Under another desktop nobody answers, and there are no labels.

### Scales

Every surface is told the scale to draw at (`wl_surface.preferred_buffer_scale`),
before it draws and when it changes, because Qt does not follow the output's.
That is the next whole scale on a screen with a fractional one, and Fluo scales
the surface down. Titlebars and named cursors are drawn at the next whole scale
too.

## Remembering setups

Fluo remembers what clients apply, and goes back to it by itself when it starts
and when a screen is plugged in or unplugged (`bin/compositor/src/setups.rs`).
A setup belongs to the set of monitors that are plugged in together: a laptop on
its own has one, and with the monitor on the desk another. It has everything
that clients can change. The panel behind a closed lid is not in the set while
there is another screen.

- **What is saved:** every configuration that a client applied and that worked,
  whichever tool it came from. Testing one, blanking and the lid save nothing.
- **Monitors never together before:** the ones that stay are left as they are. A
  new one is on, next to the others, with the mode, scale and transform of the
  last setup it was in.
- **The same monitor** has the same connector, make, model and serial number.
  Failing that, one with the same make, model and serial number will do,
  because docks do not always name their connectors the same, and cables get
  swapped.
- **What does not work anymore:** a monitor that lacks its mode, such as behind
  another cable, gets the one it prefers. When the GPU refuses the setup, the
  screens go back to what they were before, and the setup stays saved.

On a console the setups are in `$XDG_STATE_HOME/fluo/screens.yaml`, or
`~/.local/state/fluo/screens.yaml`, the most recent first and at most 100 of
them. Fluo reads the file when it starts and replaces it when a setup is
applied. To start over, delete it while logged out.

## Simulating screens

The winit backend shows one screen of the size of its window, called `Fluo-1`,
unless it is given a file with the screens to simulate. Each of them is then a
window:

```sh
fluo-compositor --screens=docs/examples/screens.yaml
```

`FLUO_COMPOSITOR_SCREENS` names the file when there is no `--screens`. On a
console, the argument is an error and the variable is ignored. Through the
session it is `fluo-session -- --screens=FILE`.

```yaml
screens:
  - name: eDP-1
    mode: 1920x1200@60
    modes: [1280x800@60]
    scale: 1.5
    make: Liri
    model: Laptop panel
    serial: "0001"
    size-mm: [286, 179]
    zoom: 0.5
  - name: DP-1
    edid: monitor.bin
    position: [1280, 0]
    transform: 90
```

| Key | Value | Without it |
| --- | --- | --- |
| `name` | The connector, which no other screen may have | An error |
| `mode` | Width, height and refresh rate, such as `1920x1080@59.94`. `@60` can be left out | The preferred one of the EDID, or else an error |
| `modes` | Others to offer to clients | None |
| `scale` | 0.1 to 10 | 1 |
| `transform` | `normal`, `90`, `180`, `270`, `flipped`, `flipped-90`, `flipped-180` or `flipped-270` | `normal` |
| `position` | Where the top left corner is on the desktop, in logical pixels | Next to the others |
| `make`, `model`, `serial` | What the EDID would say | Unknown |
| `size-mm` | Physical width and height in millimeters | Unknown |
| `edid` | A dump of an EDID, such as a copy of `/sys/class/drm/*/edid`, instead of the four above. Relative to the file | |
| `zoom` | The size of the window compared with the screen, 0.1 to 10. It changes nothing for clients | 1 |

The refresh rate is only announced: the host decides when windows are drawn. A
turned screen is shown upright, as someone who turned the monitor would see it.
When the host gives a window another size, its content is stretched, and the
screen keeps its mode.

**Plugging and unplugging.** Closing a window unplugs its screen, and closing
the last one ends the compositor. The compositor follows the file: saving it
plugs in the screens that are not there, unplugs those it no longer has, and
applies what changed about the others. A screen whose entry did not change
keeps what clients set. When the file has a mistake, the compositor prints it
and keeps the screens as they are.

**Remembering.** [Setups](#remembering-setups) are only remembered until the
compositor ends, and nothing is written, so that it always starts with what the
file says. Changing the entry of a screen forgets them all.

**Moving between windows.** The host moves the pointer, so it goes from one
window to the next as they are on the host. With a button held down, the host
keeps sending the motion to the window where it started, and Fluo carries it
over the edge onto the neighbouring screen of its own layout. Place the windows
as the screens are to have both agree.

## Current limits

- **No mirroring** and no main screen.
- **Windows do not go back** to a screen that is plugged in again.
- **No `wp-fractional-scale-v1`**, no adaptive sync and no color management.
- **No keyboard shortcuts** to move windows between screens.
