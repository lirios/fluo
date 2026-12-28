<!--
SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
SPDX-License-Identifier: CC0-1.0
-->

# Development

How to run Fluo from the source tree. [The README](../README.md) has how to
build and install it.

## Try the nested desktop

In VS Code, open **Tasks: Run Task** and run **Fluo: Run compositor**. Fluo
opens a window on the host desktop and starts
[the shell](architecture/compositor.md#the-shell-process).

**Fluo: Run compositor with several screens** opens a window for each screen of
[screens.yaml](examples/screens.yaml), which can be edited while Fluo runs. See
[simulating screens](architecture/outputs.md#simulating-screens).

The nested compositor needs a graphical session with EGL support. When running
from the dev container, it needs access to the host display and working EGL.

## Run on a console

On a console, `fluo-compositor` drives the screen itself, with the tty backend,
and needs a login session on a seat that has consoles. Log in on a free
console, with systemd-logind running, and start the session:

```sh
fluo-session
```

or select Fluo in a display manager. Ctrl+Alt+F1 to F12 switch consoles.
`--backend=tty` and `--backend=winit` choose a backend, which is otherwise
`winit` when `WAYLAND_DISPLAY` or `DISPLAY` is set, and `tty` when not. See
[the tty backend](architecture/tty-backend.md).

## Log in with greetd

`fluo-session --greeter` runs the login screen for greetd, from
`shell/greeter.qml`. See [the greeter](architecture/greeter.md), which also
has how to try it in a window with `tools/mock-greetd.py`.

## Run from a terminal

Start the compositor from the repository root, so that it finds `./shell`.

The settings schemas must be installed, or there are no keyboard shortcuts. To
use the ones of the source tree, compile them and point `SETTEI_SCHEMA_DIR` at
the result, as the VS Code tasks do:

```sh
cargo xtask build --debug
cargo run -p fluo-compositor --example compile-schemas -- data/settings target/schemas
export SETTEI_SCHEMA_DIR="$PWD/target/schemas"
export QML_IMPORT_PATH="$PWD/target/debug/qml${QML_IMPORT_PATH:+:$QML_IMPORT_PATH}"
cargo run -p fluo-compositor
```

To simulate other screens, add `-- --screens=docs/examples/screens.yaml`.

In a second terminal, run a native Wayland app. Replace
`wayland-1` with the socket name printed by Fluo:

```sh
env -u WAYLAND_SOCKET WAYLAND_DISPLAY=wayland-1 foot
```

Run `quickshell -p ./shell` to try the shell directly in an existing Wayland
session with layer-shell support.

To run a whole session, start it through the session manager. Inside another
desktop it runs on a D-Bus session bus of its own, so apps are not activated
on the host desktop. It runs `fluo-compositor` from the same directory, or
`$FLUO_COMPOSITOR`, then the XDG autostart entries meant for Fluo. Log out
from Quick Settings or with `fluo-session --logout`:

```sh
cargo build -p fluo-compositor
cargo run -p fluo-session
```

To open the settings application, on a module if you name one, with the
environment above and Fluid and `Liri.Settei` installed:

```sh
cargo run -p fluo-settings -- keyboard
```
[Settings](architecture/settings.md) describes its modules and how to open them
over D-Bus.

## Portal backend

D-Bus activation starts it. To run it from the source tree, see
[the portal](architecture/portal.md#development).

## Coding agents

Codex and Claude Code have project hooks that run Rust and QML formatters
after edits. Run the agents where Python 3, `rustfmt`, and `qmlformat`
(named `qmlformat-qt6` on Fedora) are available. In Codex, review and trust
the project hooks with `/hooks`.
