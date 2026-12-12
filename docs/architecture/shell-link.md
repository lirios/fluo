<!--
SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
SPDX-License-Identifier: CC0-1.0
-->

# The shell link

`fluo_shell_v1` (`protocols/fluo-shell-v1.xml`) is a private Wayland protocol
between the compositor and the shell. The compositor uses it to ask the shell
for the user interface that only the shell has. It shows the power choices
when the power button is interactive, and it is where other questions of this
kind go.

It is private to Fluo: the compositor and the shell are always installed
together, so it has no version history to keep.

## Why a protocol of its own

The compositor needs to tell the shell something at the moment a key is
pressed, and it must know whether anyone heard. The compositor knows the shell
by its connection: it created it, and `ClientState::shell()` marks it. A global
that only that connection sees needs no name on a bus, no policy, and no
guessing who is calling, and its absence says that no shell is there.

## The connection

Quickshell opens the connection that Qt uses from `WAYLAND_SOCKET`, and Qt
owns it. Sharing it would mean reading the same socket from two places, which
stalls whichever one does not get the data. So the compositor makes a second
connection for the shell, with `socketpair`, and passes it in
`FLUO_SHELL_SOCKET`, next to `WAYLAND_SOCKET` (`bin/compositor/src/shell.rs`).
It is also marked as the shell's, and a restarted shell gets a new one.

The shell does not trust the variable, which also reaches programs that do not
have the descriptor, or have another one of the same number, such as a second
Quickshell started from a terminal. `fluo-shell-client` asks the socket who
made it (`SO_PEERCRED`) and only takes it when that is the process in
`FLUO_COMPOSITOR_PID`. It then sets close-on-exec, so applications that the
shell starts do not get it.

## The protocol

One interface, `fluo_shell_v1`, which the shell binds once. If it binds it
again, the compositor asks the latest.

| Message | From | Meaning |
| --- | --- | --- |
| `power_menu(serial)` | compositor | Show the power choices. Not sent while the session is locked |
| `power_menu_shown(serial)` | shell | They are shown |
| `destroy` | shell | The compositor goes back to what it does without a shell |

Every question has a serial that the shell answers, and the compositor does not
wait for ever. A key press must always do something, so a shell that is not
there, or hangs, or crashed, must not make it do nothing.

## The power button

`power-button-action` set to `interactive` (the default, see
[the compositor](compositor.md#power-keys-and-the-lid-switch)) makes the
compositor ask for the power menu, in `Tty::show_power_menu`:

1. `Aurora::show_power_menu` sends `power_menu` to the shell, unless the
   session is locked or no shell is bound.
2. If it could not, the system suspends.
3. Otherwise the compositor waits 2 seconds for `power_menu_shown`
   (`power::POWER_MENU_TIMEOUT`), and suspends if it did not come.

Choosing is the shell's business. It does what the user chose by itself, with
the same services as its Quick Settings: suspend directly, and ask for
confirmation before restarting, shutting down and logging out.

## The shell

- **`crates/shell-client`** is plain Rust and tested. `Link` reads the
  connection from a thread of its own, so that a busy user interface never
  stalls the compositor, and calls back from that thread.
- **`imports/compositor`** is the QML module `Fluo.Compositor`, with the
  singleton `Compositor`: `available` says whether the link is there, and
  `powerMenuRequested()` is emitted on Qt's thread. It answers
  `power_menu_shown` only after the signal was emitted, so that an answer also
  says that the user interface is not stuck.
- **`shell/Modules/Power/PowerMenuDialog.qml`** shows the choices, and hands
  over to `PowerConfirmationDialog` to confirm. `PowerActions.qml` has the
  actions that both it and Quick Settings use.

## Tests

- The protocol's server side, in `bin/compositor/src/tests/session_lock.rs`:
  who may bind it, asking and answering, a locked session, a shell that went
  away, a shell that came back. One test connects with the real
  `fluo-shell-client`.
- `fluo-shell-client` against a compositor of its own: asking, answering, no
  link offered, the thread ending, and which descriptors it takes.
- `tests/compositor.rs`: the QML module loads, and is not available without the
  compositor.

What is not tested without a session is the shell on top of that: the dialog,
and the whole key press from a real keyboard.

## Dialogs for the portal

The portal will need the shell to show dialogs too, such as access prompts and
file choosers, and to get what the user answered. It cannot use this link: it
starts through D-Bus activation, and does not get a privileged connection, as
[the portal](portal.md#starting) explains. Nothing is built for it yet. The
questions that follow will look like the power menu here, with an identifier
that the shell answers, and what is open is the way there:

- **Through the compositor.** The portal asks the compositor, which asks the
  shell with a new message here. It keeps one place that talks to the shell,
  and the compositor knows when no shell is bound, but it makes the compositor
  carry dialogs that are none of its business.
- **Through D-Bus.** The shell serves a bus name that only the portal may call,
  which the shell can check by who owns `org.freedesktop.impl.portal.desktop.fluo`.
  It is what the portal already does with the shell's notifications, and it
  needs a service in the shell, which this link does not.

## Current limits

- **Only the power menu.** There are no other questions yet.
- **Not on the lock screen.** The power button suspends there, as the shell
  does not draw the power menu over it.
- **One output.** The dialog goes on the first screen.
