<!--
SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
SPDX-License-Identifier: CC0-1.0
-->

# The greeter

The greeter is Fluo's login screen, for [greetd](https://sr.ht/~kennylevinsen/greetd/).
greetd authenticates the user with PAM and starts the session, and has no
screen of its own: it runs a *greeter* program, as the unprivileged `greeter`
user, and talks to it over a socket. Fluo's greeter is
[Quickshell](https://quickshell.org) QML, like the shell, running in
`fluo-compositor`, which `fluo-session` starts.

## Processes

```
greetd (root)
└── fluo-session --greeter           as the greeter user, in a login session of class greeter
    └── fluo-compositor --greeter    its own process group
        └── quickshell -p share/fluo/shell/greeter.qml
                                     talks to greetd over $GREETD_SOCK

after a successful login, greetd starts fluo-session as the user: see session.md
```

Nobody is logged in while the greeter runs, so there is no session: no
launcher and no polkit agent. The compositor takes control of the greeter's
login session like it does of a user's: see
[the tty backend](tty-backend.md#login-session).

## Session manager

`fluo-session --greeter` only runs the compositor:

- **Environment:** the one a session's compositor gets, so that the compositor,
  Quickshell and the greeter find what is installed under a prefix such as
  `/usr/local`: see [the session](session.md#environment). The locale comes
  from the greeter user's settings, which by default mean the system locale.
  Changes are not followed.
- **The sessions to start:** the greeter is given them in
  `FLUO_GREETER_SESSIONS`: see [Sessions](#sessions).
- **What is left out:** it starts no D-Bus bus, owns no names, does not use
  logind or systemd, runs no autostart entries and publishes no environment.
- **How it ends:** it exits with the compositor's status, or 128 plus the
  signal that killed it. On `SIGTERM`, `SIGINT` or `SIGHUP` it stops the
  compositor's process group and exits 0.

## One shell directory, two entry points

The greeter is `shell/greeter.qml`, next to `shell/shell.qml`, and not a folder
of its own: Quickshell resolves `qs.*` imports from the directory of the entry
point, so both read the same modules. Quickshell takes a `.qml` file for `-p`,
and loads only what the entry point imports.

| Module | Used by | What |
| --- | --- | --- |
| `Modules/Login/` | the lock screen and the greeter | The blurred background, the clock, the login card, the avatar and the password field. They know nothing about PAM or greetd: they take the user, the state of the answer and the error as properties, and say what the user did with signals |
| `Modules/Power/` | the shell and the greeter | `PowerActions`, `PowerState` and the confirmation dialog. What needs a session is in `SessionActions` and `PowerMenuDialog`, which the greeter does not use |
| `Modules/Lock/` | the shell | `LockScreenState`, which checks the password with PAM, and the session lock |
| `Modules/Greeter/` | the greeter | `GreeterState`, which talks to greetd, and a window for each screen |
| `Modules/Background/`, `Theme/`, `Settings/` | both | The wallpaper and the Fluid theme |

The greeter must not import anything that needs a session, such as
`Fluo.Session`, or anything that reads the user's settings:
`BackgroundSettings` reads the settings of the greeter user, which are the
defaults.

## Compositor

`fluo-compositor --greeter` differs from a session's compositor in what it
runs and when it ends:

- **What it starts:** `greeter.qml` of the shell directory (`share/fluo/shell`,
  or `./shell`), or `$FLUO_GREETER_PATH`. It is never started locked.
- **How it ends:** a greeter that exits with status 0 has started the session,
  and the compositor exits with it, so greetd can go on. If the greeter crashes,
  it is restarted like a shell, but a greeter that exits 5 times within a minute
  ends the compositor with a failure, since nobody can log in without it, and
  greetd starts everything again. A session's compositor leaves the shell
  without one instead.
- **No argument from the environment:** only the command line asks for it, so
  a session never turns into a greeter.

The power button suspends, since the greeter does not take part in
[the shell link](shell-link.md).

## Login

Like the lock screen, the greeter opens on the clock and the date. A click or a
key shows the login card, with the key typed into it, and Escape goes back to
the clock. Both views have a transparent panel at the bottom, the size of the
shell's shelf, with a pill for the session and one for power. They are the
shell's status pills, and open popups like its ones.

`GreeterState.qml` follows greetd's protocol with Quickshell's
`Quickshell.Services.Greetd`:

1. Choosing an account opens a greetd session for it. greetd runs PAM, which
   asks its questions: usually one, the password. Choosing another one cancels
   that session and opens a new one.
2. Each question arrives with `authMessage`. The login card shows it as the
   placeholder, hides the answer unless PAM allows echo, and sends the answer
   to `respond()`. Messages that need no answer, and errors, are shown too.
3. When PAM is satisfied, greetd says `readyToLaunch` and the greeter starts
   the chosen session, asking Quickshell to quit once greetd accepts it. The
   compositor ends with it.
4. A refused answer shakes the card and starts a new greetd session for the
   same account after a moment, since greetd closes it. A password-less account
   waits for the user to confirm before it logs in.

**One answer at a time:** Quickshell reads only the first of two answers that
arrive together, so while greetd owes one, the greeter sends nothing else. A
change of account is applied when it arrives, and what was for the previous
account is ignored. A cancelled session also gets a moment to close before the
next opens.

## Accounts

The accounts are those of `Fluo.Services.AccountsService`, on the system bus,
without the system accounts, oldest first. The login card shows their pictures
side by side, with the name of the chosen one above the password. The first one
is chosen at start. A click chooses another one, as do the arrow keys once the
list has the keyboard (Shift+Tab from the password). If AccountsService has no
accounts, the card asks for the user name.

## Sessions

The session pill shows the chosen session, and opens the list of them. At
start, the session of the last login is chosen, kept in the greeter's
Quickshell state directory (`last-session`), or else Fluo. It is one choice for
all accounts.

`fluo-session --greeter` lists them, in `bin/session/src/sessions.rs`, and
passes them to the greeter in `FLUO_GREETER_SESSIONS`, as a JSON array of
`id`, `name`, `command` and `environment`. A value already set stays.

- **Fluo** is always first, with or without an installed entry. It is started
  as `FLUO_GREETER_SESSION`, which is set to the path of the running
  `fluo-session` unless it already has a value, since greetd runs the command
  with its own `PATH`.
- **Other sessions** are the entries of `wayland-sessions` in the XDG data
  directories, by name. The first directory with a file name wins. Entries
  that are `Hidden` or `NoDisplay`, or whose `TryExec` program is missing, are
  left out. X11 sessions (`xsessions`) are not offered, since greetd starts no X
  server.
- **Command:** `Exec`, with each word quoted as needed, since greetd hands the
  line to a shell.
- **Environment:** `XDG_SESSION_TYPE=wayland`, `XDG_SESSION_DESKTOP` and
  `DESKTOP_SESSION` with the file name, and `XDG_CURRENT_DESKTOP` from
  `DesktopNames`.

## Power

The power pill opens a popup with the entries of the shell's power page, except
logging out: suspend, restart and shut down. The last two ask first with the
shell's confirmation dialog (`Modules/Power/`), which runs the action when
nobody answers within a minute. The dialog opens in the overlay layer, so the
greeter's windows are in the top one.

The entries use `Fluo.Services.Computer`, so logind must allow them to the
greeter's login session.

## Installing

`cargo xtask install` puts a sample `config.toml` for greetd in
`share/fluo/greetd/`, with the path of the installed session manager:

```toml
[terminal]
vt = 1

[default_session]
command = "/usr/local/bin/fluo-session --greeter"
user = "greeter"
```

Copy it to `/etc/greetd/config.toml`, with the `greeter` user and its PAM
service (`/etc/pam.d/greetd`) that your distribution sets up for greetd. The
user needs a writable home, or `XDG_STATE_HOME`, for the Quickshell state, and
access to the seat's devices through logind.

The screens of the greeter are not set up as the user's: it has
[setups](outputs.md#remembering-setups) of its own, in the state directory of its
user.

## Trying it without greetd

`tools/mock-greetd.py` is a stand-in for greetd that accepts the password
`good`. Inside another desktop, as the compositor's winit backend does:

```sh
tools/mock-greetd.py /tmp/greetd.sock &
export GREETD_SOCK=/tmp/greetd.sock
export FLUO_GREETER_PATH="$PWD/shell/greeter.qml"
cargo build -p fluo-compositor
cargo run -p fluo-session -- --greeter
```

Logging in quits the greeter, the compositor and the session manager, and prints the session
command and environment the mock was asked to start. The environment is the one that
[running from a terminal](../development.md#run-from-a-terminal) sets up.

## Current limits

- **Sessions** are not remembered for each account, and X11 ones are not
  offered.
- **One wallpaper:** the greeter shows the default one, not the user's.
- **Not tried under greetd** on a console: the greeter and the login flow
  were run in the nested compositor against `tools/mock-greetd.py`, not as a
  real greeter session.
- **Layout:** the login card is on the first screen only, and the others show
  the background.
- **No on-screen keyboard** and no accessibility options.
