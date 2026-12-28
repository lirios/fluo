<!--
SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
SPDX-License-Identifier: CC0-1.0
-->

# The compositor

`fluo-compositor` (`bin/compositor/`) runs in two backends, described in
[the tty backend](tty-backend.md). [Screens](outputs.md) describes how it deals
with several of them, and how to simulate them in windows. This document
describes what else does not depend on the backend: how windows are decorated, how the shell runs, how the
keyboard, mice and touchpads behave, what the power keys and the lid switch
do, what happens to a user who stays away, and the settings that say so. The
keyboard shortcuts are in [keybindings](keybindings.md). The tty backend document
describes how it holds the keys and the lid, and how it turns the built-in
screen off. With `--greeter` it runs the login screen for greetd instead of the
shell: see [the greeter](greeter.md).

## Windows and decorations

Fluo asks clients that support `xdg-decoration` to leave decorations to the
compositor, and draws a Material Design 3 titlebar for them. Clients that ask
for their own decorations, or do not support the protocol, draw their own.
The `Window` type in `bin/compositor/src/window/` hides the difference from
the rest of the compositor; `surface.rs` there holds everything that depends on
the client's protocol.

Windows are moved and resized with Super and a left or right drag, and a double
click on a titlebar maximizes or restores. The keyboard shortcuts are in
[keybindings](keybindings.md#default-shortcuts).

## The shell process

The compositor starts Quickshell, from `./shell` or `$FLUO_SHELL_PATH`, over a
private Wayland socketpair, and will grant shell-only Wayland interfaces to
that connection. Applications use the regular Wayland listener. If Quickshell
exits, Fluo restarts it with a growing delay, and gives up after 5 restarts
within a minute. [The shell link](shell-link.md) is how the two talk.

## Input devices

`bin/compositor/src/peripherals.rs` reads the schemas
`io.liri.fluo.peripherals.keyboard`, `.mouse` and `.touchpad`
(`data/settings/io.liri.fluo.peripherals.settei.xml`) when the compositor
starts, and again when they change. A value that is not valid gives the key's
default. The schemas must be installed: without them the compositor says so,
and leaves the devices as they are.

### Keyboard

Both backends follow these.

| Key | Values | Default |
| --- | --- | --- |
| `repeat` | boolean | `true` |
| `repeat-rate` | Repeats per second, 1 to 200 | `25` |
| `repeat-delay` | Milliseconds before the first repeat, 1 to 10000 | `400` |
| `model` | XKB model | empty |
| `layouts` | XKB layouts | empty |
| `variants` | XKB variants, one for each layout | empty |
| `options` | XKB options | empty |
| `rules` | XKB rules, of which the first is used | empty |

Clients repeat keys themselves, so the compositor only tells them the rate and
the delay.

An empty XKB value is the default of libxkbcommon, which `XKB_DEFAULT_LAYOUT`
and the other `XKB_DEFAULT_*` variables change. To switch between several
layouts, set an option such as `grp:alt_shift_toggle`. When XKB cannot make a
keymap from the values, such as with an unknown layout, the current one stays.
A new keymap forgets Caps Lock and the chosen layout, so it is made only when
the XKB values change.

### Mice and touchpads

Only the tty backend follows these: nested, the devices belong to the host
desktop. `bin/compositor/src/backend/tty/pointers.rs` applies them with
libinput to every device, when it appears and when the settings change. A
touchpad is a device that can be tapped. Every other pointing device is a
mouse, trackpoints and trackballs included. Touchscreens and tablets are left
alone.

Both schemas have:

| Key | Values | Default |
| --- | --- | --- |
| `speed` | -1 to 1 | `0` |
| `accel-profile` | `default`, `flat`, `adaptive` | `default` |
| `natural-scroll` | boolean | `false` for mice, `true` for touchpads |
| `left-handed` | boolean | `false` |
| `middle-click-emulation` | boolean | `false` |

The touchpad's also has:

| Key | Values | Default |
| --- | --- | --- |
| `send-events` | `enabled`, `disabled`, `disabled-on-external-mouse` | `enabled` |
| `tap-to-click` | boolean | `true` |
| `tap-button-map` | `default`, `left-right-middle`, `left-middle-right` | `default` |
| `tap-and-drag` | boolean | `true` |
| `tap-and-drag-lock` | boolean | `false` |
| `disable-while-typing` | boolean | `true` |
| `scroll-method` | `default`, `two-finger`, `edge`, `none` | `default` |
| `click-method` | `default`, `areas`, `fingers` | `default` |

`default`, and a choice the device lacks, mean what libinput prefers for that
device. A setting that a device does not support at all does nothing.

With `natural-scroll` on, apps are told that scrolling is inverted
(`wl_pointer.axis_relative_direction`), so that they can follow the fingers
where that matters, such as for a slider.

## Shortcuts of applications

Virtual machines and remote desktops inhibit the desktop's shortcuts with
`keyboard-shortcuts-inhibit-unstable-v1`, so that they get them instead. Fluo
grants it at once. While the surface with the keyboard has an active inhibitor,
shortcuts and Super and drag go to it, except:

- `restore-shortcuts`, Super+Escape by default, which takes them back, and
  gives them again
- the [hardwired keys](keybindings.md#hardwired-keys)

Nothing is inhibited on the lock screen.

## Idling

`bin/compositor/src/idle.rs` counts how long there has been no input from the
keyboard, pointer or touchscreen. Opening the lid, plugging a screen in or out
and waking from sleep count too.

**Inhibitors** hold back what follows:

- `idle-inhibit-unstable-v1`, which video players use, while their surface can
  be seen: a window that is not minimized, a layer surface, or the lock
  surface while locked. A window covered by another still counts.
- logind's `idle` locks, taken by [the portal](portal.md#inhibit),
  [`ScreenSaver.Inhibit`](session.md#orgfreedesktopscreensaver) or
  `systemd-inhibit`. Only the tty backend follows them, through logind's
  `BlockInhibited` and `BlockWeakInhibited`.

While something inhibits, nothing new happens, but a screen that is off stays
off. A screen that is only dimmed gets its brightness back, as it is no longer
about to blank. Waiting starts over once the last inhibitor is gone.

**`ext-idle-notify-v1`** tells clients that the user has been away, for as long
as each asks. An inhibitor that appears wakes them, except for the input idle
notifications of version 2, which only look at input. Fluo serves the protocol
itself, because smithay's implementation needs the event loop to run over the
compositor's state.

**On a console** the compositor also does this, after the delays of the
[power settings](#settings). Nested, the host desktop does.

| When | What |
| --- | --- |
| The first of blanking and locking, or after 5 minutes when both are off | Sets logind's idle hint, which `ScreenSaver.GetSessionIdleTime` and logind's `IdleAction` read. Input clears it |
| `idle-lock-delay` | Asks logind to lock the session, and the shell locks. The greeter does not |
| `idle-blank-delay` | Turns the screen off. Input turns it on again, and reaches whatever has the keyboard or the pointer |
| Shortly before `idle-blank-delay`, with `idle-dim` | Lowers the backlight to `idle-dim-brightness`: 30 seconds before, or halfway there when blanking comes sooner than in a minute. Input restores it: see [the tty backend](tty-backend.md#backlight) |
| `idle-suspend-delay`, or `idle-suspend-delay-on-ac` | Suspends |

Suspending also respects `sleep` locks, those of the portal and
`PowerManagement.Inhibit` included, which would not stop the user from
suspending: see [the session](session.md#locking). When a lock or the power
source is in the way, Fluo looks again within a minute. A suspend that logind
refuses is tried again after a minute, for as long as the user stays away.

While another session is in front, nothing happens to this one, and its idle
hint is set, so that it does not keep the system from counting as idle.

## Power keys and the lid switch

Only the tty backend holds logind's inhibitors for the power, suspend and
hibernate keys and the lid switch, so only it handles them.
`bin/compositor/src/power.rs` decides what they ask of logind, from the
settings, and `bin/compositor/src/logind.rs` asks it.

### Settings

The schema is `io.liri.fluo.power` (`data/settings/io.liri.fluo.power.settei.xml`),
read with settei like the session reads the locale. The compositor reads it
when it starts, and again when it changes. The schemas must be installed: the
defaults are only there. Without them the compositor says so and does not take
the keys and the lid from logind, which handles them as `logind.conf` says.

| Key | Values | Default |
| --- | --- | --- |
| `power-button-action` | `interactive`, `suspend`, `hibernate`, `power-off`, `nothing` | `interactive` |
| `power-button-long-press-action` | `nothing`, `suspend`, `hibernate`, `power-off` | `nothing` |
| `lid-close-action` | `suspend`, `hibernate`, `lock`, `nothing` | `suspend` |
| `lid-close-action-on-ac` | the same | `suspend` |
| `idle-dim` | `true`, `false` | `true` |
| `idle-dim-brightness` | Percent of the maximum brightness, 1 to 100 | `30` |
| `idle-blank-delay` | Seconds, or 0 for never | `300` |
| `idle-lock-delay` | Seconds, or 0 for never | `300` |
| `idle-suspend-delay` | Seconds, or 0 for never | `900` |
| `idle-suspend-delay-on-ac` | Seconds, or 0 for never | `0` |

The `idle-` keys are what [idling](#idling) does. A value that is not one of
these gives the key's default.

### What they do

- **Suspend and hibernate keys** (`KEY_SLEEP` and `KEY_SUSPEND`) suspend and
  hibernate, whatever the settings say.
- **Power button** (`KEY_POWER` and `KEY_POWER2`) does what
  `power-button-action` says. `interactive` should ask the shell to show its
  power choices through [the shell link](shell-link.md). The shell shows them,
  and the system suspends instead when it cannot be asked or does not answer.
- **Holding the power button** for 5 seconds, as long as logind waits, does
  `power-button-long-press-action` instead, and releasing the button after
  that does nothing. The default is `nothing`, as in logind. When it is
  something else, a short press acts on release, because that is when Fluo
  knows it was short. When both would do the same thing, there is nothing to
  tell apart, and the button acts as soon as it is pressed. Leaving the
  console while the button is down does neither.
- **Lid closed** does what `lid-close-action` says on battery, and
  `lid-close-action-on-ac` while the mains power the system. Neither applies
  when another screen is in use: then the built-in screen goes off and nothing
  else happens. Neither applies either to a lid that was closed when Fluo
  started.
- **Lid closed with `lock`** asks logind's session to lock, as
  `loginctl lock-session` does. The shell locks the screen, because it follows
  the session's `Lock` signal. The compositor never locks by itself.
- **Unplugging the other screen** behind a closed lid does what a closing lid
  does, because nothing is in use anymore.

**AC** is read from `/sys/class/power_supply` when the lid closes: a supply of
type `Mains` or `USB*` that is online. A laptop charged over USB-C counts. Fluo
does not follow logind's `HandleLidSwitchExternalPower` and
`HandleLidSwitchDocked`, or anything else in `logind.conf`: these settings
replace it, once the compositor holds the inhibitors.

### Asking logind

Power actions are `Suspend(false)`, `Hibernate(false)` and `PowerOff(false)`,
through `fluo_logind::power::perform`, and locking is `Session.Lock()`. They
run on a thread of their own, so that D-Bus never blocks rendering or input,
and the event loop only hears about the failures, which it prints. They never
let polkit ask for a password: an active local session may do them without.

## Current limits

- **`interactive` suspends on the lock screen**, where the shell does not draw
  the power menu.
- **A blank screen** does not swallow the key that turns it on.
- **The power button and the lid** do not ask applications that hold back
  logging out.
- **Long press** only for the power button, with a fixed duration. logind also
  has one for the suspend and hibernate keys, which by default hibernates for
  the suspend key. Fluo does nothing for them.
- **No setting for the docked case**: it always turns the built-in screen off.
