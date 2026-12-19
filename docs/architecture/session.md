<!--
SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
SPDX-License-Identifier: CC0-1.0
-->

# Session

`fluo-session` (`bin/session/`) brings up a Fluo session, keeps it running,
and takes it down again. It replaces the C++ session manager of
[lirios/session](https://github.com/lirios/session). It does the same job, in
Rust, with two differences:

- There are no plugins. The old session modules (shell, services, autostart and
  the locale daemon) are plain modules of one binary.
- The display server it runs is `fluo-compositor`, which starts Quickshell
  itself, instead of `liri-shell`.

## Processes

```
display manager or terminal
└── fluo-session                     owns io.liri.Fluo.SessionManager, io.liri.Fluo.Launcher
    │                                org.freedesktop.ScreenSaver and
    │                                org.freedesktop.PowerManagement
    ├── fluo-compositor              its own process group
    │   └── quickshell               on a private Wayland connection
    ├── autostart applications       without systemd, one process group each
    └── launched applications        without systemd; under systemd they live in
                                     app-fluo-<id>-<pid>.scope units instead
```

The compositor is a direct child of the session in every mode, as in KDE and
COSMIC. systemd, when the session uses it, only runs the graphical session
target, XDG autostart and environment imports. If the compositor exits, the
session ends.

### Readiness

The session passes the write end of a pipe to the compositor in
`FLUO_READY_FD`. The compositor writes `KEY=VALUE` lines to it. The session
accepts only `WAYLAND_DISPLAY` and `DISPLAY`. The first `WAYLAND_DISPLAY`
line means the compositor accepts clients.

- **Not ready in time:** the session waits up to 30 seconds. If the compositor
  exits first, even with status 0, or the time runs out, the session fails.
- **Later lines:** the session keeps reading until the pipe is closed. A later
  line updates the environment and publishes it again; a future Xwayland
  would report `DISPLAY` this way. Today the compositor closes the pipe right
  after its first line.
- **Without the session:** if `fluo-compositor` runs without `FLUO_READY_FD`,
  nothing is written.

## Choosing the D-Bus bus

The session is *nested* when it inherits `WAYLAND_DISPLAY` or `DISPLAY`, that
is, when it runs inside another desktop.

| Situation | Bus |
| --- | --- |
| Nested | A private bus: the session runs itself again under `dbus-run-session`, marked with `FLUO_SESSION_BUS=1` |
| Real login, `DBUS_SESSION_BUS_ADDRESS` set | The user's bus |
| Real login, no session bus | A private bus, as when nested |

A nested session must not use the host's bus: apps that bus activates would
open on the host desktop.

## Startup

1. **Root check:** refuse to run as root. Debug builds allow it.
2. **Bus:** choose the bus, as above.
3. **Environment:** build the child environment (see [Environment](#environment)).
4. **Bus names:** own `io.liri.Fluo.SessionManager` and `io.liri.Fluo.Launcher`.
   If either is taken, another session runs on this bus, and the session exits
   with an error. `org.freedesktop.ScreenSaver` and
   `org.freedesktop.PowerManagement` are optional: if another program owns
   them, the session warns and goes on.
5. **logind:** when not nested, find the login session and delay shutdown
   (see [logind](#logind)).
6. **Compositor:** start it, and wait until it is ready.
7. **Environment again:** set `WAYLAND_DISPLAY` to the compositor's socket,
   drop `DISPLAY` unless the compositor sent one, and publish the environment
   to D-Bus activation.
8. **Graphical session:** start `fluo-session.target` with systemd, or run the
   autostart entries without it.

## Shutdown

A shutdown starts on any of these:

- logging out, with `Logout()` or `fluo-session --logout`, unless an
  application [holds it back](#holding-back-a-logout)
- `SIGTERM`, `SIGINT` or `SIGHUP`
- the compositor exiting
- logind's `PrepareForShutdown(true)`
- `fluo-session.target` stopping from outside

Unless the compositor has exited, or systemd is already stopping the target,
the session first [asks its clients](#query-end). It then takes things down in
reverse order:

1. **Applications**, first, so they can still save while the compositor runs.
   - With systemd: start `fluo-session-shutdown.target` with
     `replace-irreversibly` and wait for the job, for at most 10 seconds. It
     conflicts with `graphical-session.target`, which stops the session target,
     autostart and the application scopes. Then remove the session's variables
     from the systemd environment.
   - Without systemd: send `SIGTERM` to the process groups of launched
     applications, then to those of autostart applications, newest first.
     Groups still there after 5 seconds get `SIGKILL`.
2. **The compositor's process group**, with Quickshell in it: `SIGTERM`, then
   `SIGKILL` after 5 seconds.
3. **The shutdown delay**, last, so that the system shuts down only after the
   session is down.

The exit status is 0 for a logout, a signal or a system shutdown. If the
compositor exited on its own, the session exits with the compositor's
status, or 128 plus the signal that killed it.

### Query end

Programs that want to save, or hear that the session is over, call
`RegisterClient()` on [`io.liri.Fluo.SessionManager`](#iolirifluosessionmanager).
The session then:

1. emits `SessionStateChanged(2)`, query end
2. waits until every client has called `QueryEndResponse()` or left the bus,
   for at most 2 seconds. Another signal, or the compositor exiting, ends the
   wait too.
3. emits `SessionStateChanged(3)`, ending, and takes the session down without
   waiting any longer

Only an [inhibitor](#holding-back-a-logout) calls a logout off. The session
also emits state 3 when it ends without a query end.

The [portal backend](portal.md#inhibit) is such a client, for applications that
monitor the session.

### Holding back a logout

An application holds back logging out or switching users with `Inhibit()` on
[`io.liri.Fluo.SessionManager`](#iolirifluosessionmanager), usually through the
[portal](portal.md#inhibit), before or during the query end. If a logout
inhibitor is there after the query end of `Logout()`, the session:

1. emits `SessionStateChanged(1)`, running again
2. emits `LogoutBlocked()`, and goes on running

The shell then shows who holds it back, with *Log out anyway*, which calls
`ForceLogout()`. `fluo-session --logout --force` does the same. Its
confirmation of a restart or a power off shows them too, because a shutdown
cannot be called off once logind has begun it. Nothing runs by itself while
there is an objection.

Signals, a system shutdown and the compositor exiting end the session whatever
holds it back.

Fluo has no way to switch users but the console keys, which stay, so user
switching inhibitors are only listed.

## Environment

The session keeps the environment for its children in a map of its own.
Changing the process environment is not safe once other threads run, so it
does that only for the install directories below, before it
starts any: it reads its own settings, such as the [locale](#locale), and
settei looks for their schemas in `XDG_DATA_DIRS`.

- **XDG base directories:** `XDG_DATA_HOME`, `XDG_CONFIG_HOME`,
  `XDG_CACHE_HOME`, `XDG_DATA_DIRS` and `XDG_CONFIG_DIRS` get their
  specification defaults when unset or empty.
- **Install directories:** a prefix such as `/usr/local` is not searched by Qt
  or the dynamic linker, so the session adds where it was built to be
  installed, together with Fluid and Settei: `bin` to `PATH` and `share` to
  `XDG_DATA_DIRS`, first, and the library, QML module and Qt plugin directories
  to `LD_LIBRARY_PATH`, `QML_IMPORT_PATH` and `QT_PLUGIN_PATH`, last. It leaves
  out directories that do not exist and those under `/usr` but not
  `/usr/local`. `LD_LIBRARY_PATH` is needed because Fluid's QML plugins do not
  say where its libraries are. On logout, systemd is told to forget the
  variables that only exist because of this.
- **Always set:** `XDG_CURRENT_DESKTOP=Fluo`, `XDG_SESSION_DESKTOP=fluo`,
  `DESKTOP_SESSION=fluo`, `XDG_SESSION_TYPE=wayland` and
  `QT_QPA_PLATFORM=wayland`.
- **Always removed:** `NOTIFY_SOCKET` and `FLUO_SESSION_BUS`. Without
  `FLUO_SESSION_BUS`, a session started from a Fluo terminal still gets a bus
  of its own.
- **When nested:** `XDG_SESSION_ID`, `XDG_SEAT` and `XDG_VTNR` are removed.
  They describe the host's login session, and the shell must not touch it.
- **When logind found the session from the process ID:** `XDG_SESSION_ID` is
  added, so the shell finds it too.
- **Display:** the compositor still gets the host's `WAYLAND_DISPLAY` and
  `DISPLAY`, since it opens its window there. Everything started later gets
  the compositor's socket.

### Publishing

The environment goes to `org.freedesktop.DBus.UpdateActivationEnvironment`
and, under systemd, to `org.freedesktop.systemd1.Manager.SetEnvironment`.

- **Left out, as upstream did:** `XDG_SEAT`, `XDG_SESSION_CLASS`,
  `XDG_SESSION_ID`, `XDG_VTNR`, `BASH_FUNC*`, `NOTIFY_SOCKET`,
  `FLUO_READY_FD`, and anything that is not UTF-8.
- **`DISPLAY`:** the bus cannot unset a variable, and its own environment may
  still name the host's display, so a missing `DISPLAY` is published as
  empty.

### Locale

The `io.liri.fluo.locale` settings (`data/settings/`) have two keys:

| Key | Sets |
| --- | --- |
| `language` | `LANG` and `LC_MESSAGES`, plus `LANGUAGE` without the codeset |
| `region` | `LC_CTYPE`, `LC_NUMERIC`, `LC_TIME`, `LC_COLLATE`, `LC_MONETARY`, `LC_PAPER`, `LC_NAME`, `LC_ADDRESS`, `LC_TELEPHONE`, `LC_MEASUREMENT` and `LC_IDENTIFICATION` |

- **Defaults:** an empty value means the system locale: `LANG` from
  `org.freedesktop.locale1`.
- **Missing schema:** if settei does not know the schema, the inherited locale
  stays.
- **Changes:** they are published again as they happen. Only applications
  started afterwards see them.

The session reads settings with settei's Rust API, built without its `qml`
feature, so it does not link Qt.

## systemd

The session uses the systemd user manager unless:

- `--no-systemd` is given,
- the bus is private,
- `org.freedesktop.systemd1` is not on the bus, or
- `graphical-session.target` is already active, because another graphical
  session owns it.

The session logs which of these applies. It also falls back to running
autostart itself if starting `fluo-session.target` fails.

| Unit | Contents |
| --- | --- |
| `fluo-session.target` | `BindsTo=graphical-session.target`, and pulls in `graphical-session-pre.target` and `xdg-desktop-autostart.target` |
| `fluo-session-shutdown.target` | Conflicts with `graphical-session.target` and `graphical-session-pre.target`, to stop them on logout |

- **Install location:** `cargo xtask install` puts the units in
  `<prefix>/lib/systemd/user`, or in `--systemd-user-unit-dir`.
- **Autostart:** under systemd, `systemd-xdg-autostart-generator` handles
  autostart. It reads `XDG_CURRENT_DESKTOP` from the systemd environment, and
  the session sets that before it starts the target.
- **Order:** the session calls `Subscribe()` once, listens for `JobRemoved`
  before starting a job, and waits for the job to finish.

## XDG autostart without systemd

- **Where:** entries come from `$XDG_CONFIG_HOME/autostart`, then each
  `$XDG_CONFIG_DIRS/autostart`. The first directory with a file name wins,
  even when that entry is hidden.
- **Skipped entries:**
  - `Type` is not `Application`
  - `Hidden=true` or `X-GNOME-Autostart-enabled=false`
  - `OnlyShowIn` leaves out `Fluo`, or `NotShowIn` names it
  - the `TryExec` program is not found
  - `Terminal=true`
- **Running:** each entry runs in its own process group, in its `Path=`
  directory, with the session environment. The session stops them on logout.

## D-Bus API

### `io.liri.Fluo.SessionManager`

The object is at `/io/liri/Fluo/SessionManager`.

| Member | Description |
| --- | --- |
| `Logout()` | Ends the session, unless an application [holds that back](#holding-back-a-logout). The reply comes before the session goes away. |
| `ForceLogout()` | Ends the session, whatever holds it back |
| `Inhibit(s app_id, s reason, u flags)` | Holds back logging out (1), switching users (2) or both, until `Uninhibit` or the caller leaves the bus. Returns a cookie |
| `Uninhibit(u cookie)` | Lets go, if the cookie is the caller's |
| `ListInhibitors()` | `a(ssu)`: application ID, reason and flags |
| `InhibitorsChanged()`, `LogoutBlocked()` | Signals |
| `RegisterClient()` | Has the caller asked in the [query end](#query-end), until it leaves the bus |
| `QueryEndResponse()` | The caller's answer to it |
| `SessionStateChanged(u)` | Signal: 2, query end, or 3, ending |

Owning the name also keeps a second session off the bus, and tells clients
that a session runs.

`fluo-session --logout` calls `Logout()`, or `ForceLogout()` with `--force`,
waiting at most 2.5 seconds. If no session runs, it does nothing and exits 0.
It also exits 0 when the logout is then called off.

### `io.liri.Fluo.Launcher`

The object is at `/io/liri/Fluo/Launcher`.

| Member | Description |
| --- | --- |
| `LaunchApplication(s app_id, as uris)` | Starts an application by desktop file ID, with or without `.desktop`, opening `uris` |
| `LaunchAction(s app_id, s action)` | Runs one of its `[Desktop Action]` groups |

Errors are `io.liri.Fluo.Launcher.Error.NotFound`, `.NotReady`, before the
compositor is ready, and `.Failed`.

**Finding the entry:**

- The launcher looks in `$XDG_DATA_HOME/applications`, then each
  `$XDG_DATA_DIRS/applications`. A dash in an ID may stand for a
  subdirectory, so `kde-foo` can be `kde/foo.desktop`.
- A `Hidden=true` entry is not found.
- `Terminal=true` is not supported yet.

**`DBusActivatable=true`:** the entry is started with
`org.freedesktop.Application` `Activate`, `Open` or `ActivateAction`, through
the bus. If that fails, it runs `Exec`.

**The command line:** it follows `Exec` and the specification's quoting rules.

- `%u` is the first URI and `%U` all of them.
- `%f` and `%F` are the same for local `file:` URIs, as paths; other URIs are
  left out.
- `%i` becomes `--icon <Icon>`, `%c` the name, and `%k` the file.
- A field code with nothing to put in removes its argument.

The application gets the session environment, without the shell's
`WAYLAND_SOCKET`, and runs in its `Path=` directory.

#### Scopes

Under systemd each application gets a transient scope of its own:

```
app-fluo-<escaped app ID>-<pid>.scope
    Slice=app.slice
    PartOf=graphical-session.target
    After=graphical-session.target
    CollectMode=inactive-or-failed
```

The name follows systemd's convention for desktop applications, so portals and
`systemd-oomd` can tell applications apart, and logging out stops them.

**Waiting for the scope:** the application must be in its scope before it
starts other processes. The session runs `fluo-session --exec-after-fd=<fd>
-- <command>`, which waits until the session closes a pipe and then replaces
itself with the command, keeping its process ID. The session creates the
scope for that process ID and waits for the job, for at most 2 seconds, before
closing the pipe.

A blocking `pre_exec` can't be used instead: Rust's process spawning waits
for `exec` to succeed, so blocking before `exec` would also block the session.

If the scope cannot be created, the application still runs, in the session's
cgroup.

Without systemd, the session tracks the application's process group and
stops it on logout.

### `org.freedesktop.ScreenSaver`

The interface is at `/ScreenSaver` and `/org/freedesktop/ScreenSaver`. It is
a thin layer over logind:

| Member | Description |
| --- | --- |
| `Lock()` | Calls logind's `Session.Lock()`; logind tells the shell |
| `SetActive(b)` | `true` locks, as `Lock()`, and returns true; `false` returns false, because only the user can unlock |
| `GetActive()`, `ActiveChanged(b)` | Follow the session's `LockedHint`, which the shell sets |
| `GetActiveTime()` | Seconds since `LockedHint` became true |
| `GetSessionIdleTime()` | From `IdleHint` and `IdleSinceHintMonotonic` |
| `Inhibit(s, s)`, `UnInhibit(u)` | Each cookie holds a logind `idle` block inhibitor. A program's cookies go away when it leaves the bus. |
| `SimulateUserActivity()` | Does nothing: only input counts as [activity](compositor.md#idling) |
| `Throttle()`, `UnThrottle()` | Do nothing |

When nested, `Lock()` only warns, and inhibitors are only counted.

### `org.freedesktop.PowerManagement.Inhibit`

Some applications use it to keep the system from suspending. The interface is
at `/org/freedesktop/PowerManagement/Inhibit`, under that name and
`org.freedesktop.PowerManagement`.

| Member | Description |
| --- | --- |
| `Inhibit(s, s)`, `UnInhibit(u)` | Each cookie holds a logind `sleep` [weak lock](#locking). A program's cookies go away when it leaves the bus. |
| `HasInhibit()`, `HasInhibitChanged(b)` | Whether there is any cookie |

### Left out from upstream

These upstream members are not ported:

- **`SetEnvironment` and `UnsetEnvironment`.** lirios/shell used them to
  publish `WAYLAND_DISPLAY` and Xwayland's `DISPLAY`, which the ready pipe does
  now. Other programs can use `dbus-update-activation-environment --systemd`.
- **The session's `SetIdle`, `Lock`, `Unlock`, `Locked` and `Unlocked`.** The
  shell locks, and logind connects them (see [Locking](#locking)).
  [Idle](compositor.md#idling) belongs to the compositor, talking to logind. An unauthenticated `Unlock`
  would let any program on the bus unlock the screen.
- **`LaunchDesktopFile` and `LaunchCommand`.** Nothing in Fluo needs them.
- **`io.liri.Shell`, the readiness name.** The ready pipe replaces it.
- **Plugins, `--disable-modules` and `--list-modules`.**

## logind

When not nested, the session finds its login session with
`GetSession($XDG_SESSION_ID)`, or else `GetSessionByPID`. It then:

- sets the idle hint to false, as a new session is not idle
- delays `shutdown` (`Fluo/Shutdown`), so it can log out first

Inhibitor descriptors are close-on-exec, so no child keeps one after the
session lets go.

The compositor is the session's controller in logind. It finds the same login
session from the `XDG_SESSION_ID` the session passes on, even when the session
found it by process, and opens the GPU and the input devices through it: see
[the tty backend](tty-backend.md#login-session). Nested, it leaves the host's
login session alone, as the session does.

Unlike upstream, the session does not block the power, suspend and hibernate
keys or the lid switch. Whoever blocks them in logind must handle them, and
only the compositor reads the input devices, so on a console the compositor
blocks them and handles them: see
[the tty backend](tty-backend.md#power-keys-and-the-lid-switch). Nested, nobody
does, and the host desktop keeps them.

If logind is missing or does not know the session, the session runs without
it.

## Battery warnings

`bin/session/src/battery/` warns with notifications when a battery runs low.
The session does it because it runs for as long as the session does, also while
the shell restarts. The greeter runs no session, so it warns about nothing, and
neither does a nested session, as the host desktop warns already.

It follows UPower's devices through [`fluo-power`](computer.md) and goes by
their `WarningLevel`, so `UPower.conf` decides what "low" means. UPower also
takes the critical action when the battery reaches the action level, so Fluo
only says what will happen, from `GetCriticalAction`.

| What | Warned about |
| --- | --- |
| The computer's battery | As `DisplayDevice`, which stands for all of them. When a UPS takes its place there, each battery on its own |
| Each UPS | Also when it starts discharging |
| Each peripheral | A device whose `PowerSupply` is false, named by its model |

- Each device is warned about once per level: low, critical and action. A
  higher level replaces the notification, and critical and action are urgent.
- The notification is closed when the device charges again or goes away.
- When there is no notification server yet, or it goes away, the warnings are
  sent to the next one, except those the user dismissed. No server is started
  for them by D-Bus activation.
- The texts are in English: the programs written in Rust have no translations.

`tests/battery.rs` runs the session against a mock UPower and notification
server.

## Locking

The shell does the locking, through `ext-session-lock-v1` (`Lock.qml`).
logind is the hub between it and everything else:

| Trigger | Path |
| --- | --- |
| Lock button | The shell locks |
| `loginctl lock-session`, `ScreenSaver.Lock()` | logind's `Lock` signal goes to the shell, which locks |
| `loginctl unlock-session` | logind, after polkit, sends `Unlock`; the shell unlocks |
| Suspend | logind's `PrepareForSleep(true)`; the shell locks, then releases its sleep delay inhibitor |
| Lock state | Once the compositor confirms the lock, the shell sets `LockedHint`; ScreenSaver and other logind clients follow it |

These are the inhibitors and who holds them:

| Inhibitor | Mode | Held by |
| --- | --- | --- |
| Power, suspend and hibernate keys | block | Compositor, on a console (`Fluo/Keys`) |
| Lid switch | block | Compositor, on a console (`Fluo/Lid`) |
| Shutdown | delay | Session |
| Sleep | delay | Shell, which releases it once `LockedHint` is true, or after 2 seconds |
| Idle, for each ScreenSaver cookie | block | Session |
| Sleep, for each PowerManagement cookie | block-weak | Session |
| Idle and sleep that [applications ask the portal for](portal.md#inhibit) | block and block-weak | Portal backend |

**Weak locks.** Since systemd 257, a `block` lock also holds back the user who
owns it: to suspend anyway, logind wants an administrator to authenticate. The
`sleep` locks that Fluo takes for applications are therefore `block-weak`,
which logind holds against others but not against the user's own requests,
such as Suspend in the power menu, the power button or the lid. Suspending
[when idle](compositor.md#idling) checks for them itself. Before systemd 257,
which has no such mode, they are `block` locks, which did not hold back their
owner then.

### `Fluo.Session`

The `Fluo.Session` QML module (`imports/session/`) is the shell's side. It is
written in Rust like [Computer](computer.md), and only turns events into
properties. `fluo-session-client` (`crates/session-client/`) calls the session
and the launcher on the session bus, from a thread of its own, and
`fluo_logind::ScreenLock` follows the login session: the `Lock` and `Unlock`
signals, the locked hint, and the sleep delay with its 2 second limit. Its
`Session` singleton provides:

| Member | Description |
| --- | --- |
| `canLogout`, `canLaunch` | Whether `fluo-session` runs |
| `logout()`, `forceLogout()` | Call `Logout()` and `ForceLogout()` |
| `logoutBlockers`, `logoutBlocked()` | The applications that hold back logging out, as `{who, why}`, and `LogoutBlocked` |
| `switchUserBlockers` | Those that hold back switching users, as `{who, why}` |
| `sleepBlockers`, `refreshSleepBlockers()` | Those whose logind locks keep the system from sleeping, looked for when asked |
| `launchApplication(appId, uris)`, `launchAction(appId, actionId)` | Calls the launcher; a failure emits `launchFailed(appId, message)` |
| `loginAvailable` | Whether the login session named by `XDG_SESSION_ID` was found |
| `lockedHint` | Writable; sets logind's `LockedHint` |
| `lockRequested()`, `unlockRequested()` | From logind, and `lockRequested()` before sleep |

`XDG_SESSION_ID` is removed when nested, so a nested shell never touches the
host's login session.

`tests/session.rs` tests what QML sees of the module, against mock
`fluo-session` and logind.

The shell uses it like this:

- **Locking:** `LockScreenState.qml` locks and unlocks on its signals, and
  `Lock.qml` binds `lockedHint` to `WlSessionLock.secure`.
- **Launching:** `Shelf/AppStarter.qml` starts applications through it. Without
  the session, it falls back to `Quickshell.execDetached()`.
- **Logging out:** `PowerPage.qml` logs out through it, or ends the compositor
  without the session.
- **Who is in the way:** the power page and the power menu name the
  applications that block sleep or logging out, and
  `PowerConfirmationDialog.qml` lists those of the logout. While another
  dialog is open, it waits for its turn. The power menu also names those that
  block switching users, which Fluo cannot do yet.

## Command line

```
fluo-session [--no-systemd] [-- COMPOSITOR_ARGS...]
fluo-session --greeter [-- COMPOSITOR_ARGS...]
fluo-session --logout
```

`--greeter` runs the login screen for greetd instead of a session, and nothing
on this page applies to it beyond the environment: see
[the greeter](greeter.md#session-manager).

The arguments after `--` go to `fluo-compositor`.

| Variable | Meaning |
| --- | --- |
| `FLUO_COMPOSITOR` | The compositor to run, instead of `fluo-compositor` next to `fluo-session` |
| `FLUO_READY_FD` | Set for the compositor: the pipe for its readiness |
| `FLUO_SESSION_BUS` | Set by the session on its private bus, so it does not start another |
| `FLUO_GREETER_SESSION` | Set for the greeter: the program that starts Fluo |
| `FLUO_GREETER_SESSIONS` | Set for the greeter: the [sessions it offers](greeter.md#sessions) |

## Current limits

- **Lock integration** only works on a real login. A nested session has no
  login session of its own.
- **`Terminal=true` applications** are not started.
- **Activation tokens:** none is passed to launched applications, so they
  don't take focus through xdg-activation.
- **`DBusActivatable` applications** start through D-Bus activation, and do not
  get an `app-fluo-*` scope.
