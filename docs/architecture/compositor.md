<!--
SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
SPDX-License-Identifier: CC0-1.0
-->

# The compositor

`fluo-compositor` (`bin/compositor/`) runs in two backends, described in
[the tty backend](tty-backend.md). This document describes what does not
depend on the backend: what the power keys and the lid switch do, and the
settings that say so. The keyboard shortcuts are in
[keybindings](keybindings.md). The tty backend document describes how it holds the keys
and the lid, and how it turns the built-in screen off.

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

A value that is not one of these gives the key's default.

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
- **Long press** only for the power button, with a fixed duration. logind also
  has one for the suspend and hibernate keys, which by default hibernates for
  the suspend key. Fluo does nothing for them.
- **No setting for the docked case**: it always turns the built-in screen off.
