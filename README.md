# Fluo

Fluo is the Liri desktop environment.

## Quick start

### Set up VS Code

Open the repository in VS Code with the **Dev Containers** extension and run
**Dev Containers: Reopen in Container**. The Fedora Rawhide image provides
Qt 6.12 or newer, Quickshell, and the Rust and C++ toolchains. VS Code installs
rust-analyzer, C/C++, and Qt QML inside the container.
Outside the container, the compositor also needs the Pango, Cairo, libdrm,
libinput, GBM and libudev (`systemd-devel`) development packages.

Build Fluo from the integrated terminal:

```sh
cargo xtask build --debug
```

This builds the programs, the QML modules and the shaders. `cargo build` alone
builds the programs, but leaves the modules without their `qmldir`.

Codex and Claude Code have project hooks that run Rust and QML formatters
after edits. Run the agents where Python 3, `rustfmt`, and `qmlformat`
(named `qmlformat-qt6` on Fedora) are available. In Codex, review and trust
the project hooks with `/hooks`.

### Install

Build a release and install it under `/usr/local`:

```sh
cargo xtask build
sudo -E cargo xtask install --no-build
```

`--no-build` keeps cargo from building as root, so give both commands the same
options. Without it, `install` builds first.

| Option | Default | Contents |
| --- | --- | --- |
| `--prefix` (or `PREFIX`) | `/usr/local` | Where everything below goes |
| `--bindir` | `bin` | `fluo-compositor`, `fluo-session` and `fluo-settings` |
| `--libexecdir` | `libexec` | The portal backend |
| `--libdir` | `lib` or `lib64` | Chosen like CMake's GNUInstallDirs does |
| `--qmldir` | `<libdir>/qt6/qml` | The QML modules |
| `--datadir` | `share` | The shell, wallpapers, settings schemas and desktop files |
| `--systemd-user-unit-dir` | `lib/systemd/user` | The session and portal units |
| `--destdir` (or `DESTDIR`) | | Staging directory for packaging |

The Quickshell files run directly as QML. The shaders in `shell/Shaders/` are
compiled with Qt Shader Tools and installed to `share/fluo/shell/Shaders/`, so
they are only available to an installed shell. The settings schemas are
compiled by `settei-compile-schemas`, from
[settei](https://github.com/lirios/settei), when it is installed.

`fluo-session` adds the prefix to the environment of the session, so Fluid and
Settei are found when installed next to Fluo: see
[the session](docs/architecture/session.md#environment). To run Fluo's other
programs from a terminal outside it, after installing into a custom prefix,
source the generated environment script:

```sh
cargo xtask install --prefix "$HOME/.local"
. target/release/prefix.sh
```

The script adds the existing binary, library, Qt plugin, QML import and data
directories of that prefix to this shell's environment.

Run the tests of the QML modules, which use a private D-Bus bus instead of the
system one:

```sh
cargo xtask test --debug
```

`cargo test` runs the tests of the Rust crates.

### QML modules

`imports/` holds Fluo's QML modules, one per subdirectory, written in Rust with
[cxx-qt](https://github.com/KDAB/cxx-qt). Cargo builds them and they need
`qmake` from Qt. `cargo xtask build --debug` assembles them in
`target/debug/qml/`, and they are installed to `lib/qt6/qml/` (`lib64` on some
distributions). The shell imports them, so build them before running it from the
source tree, and add `target/debug/qml/` to `QML_IMPORT_PATH`. The VS Code tasks
do this already.

`Fluo.Services.AccountsService` provides a frontend to
[AccountsService](https://gitlab.freedesktop.org/accountsservice/accountsservice)
(see [accounts](docs/architecture/accounts.md)):

```qml
import QtQuick
import Fluo.Services.AccountsService

Column {
    Text {
        text: Accounts.currentUser?.displayName ?? ""
    }

    Repeater {
        model: Accounts.users

        Text {
            required property UserAccount user

            text: user.userName
        }
    }
}
```

`Accounts` and `UserAccount` properties are read-only. Change them with the
setter methods, such as `setRealName()`, and handle `requestFailed` for errors.
Changes that need authorization also need a polkit agent in the session.
`Fluo.Services.Polkit` has `AuthorizedAction`, a lock for a polkit action that
the user opens by authenticating: see [polkit](docs/architecture/polkit.md).

`UserAccount.loginHistory` lists past and open sessions. Expiration settings
and the languages used on the system are read on demand, with
`UserAccount.loadExpirationPolicy()` and `Accounts.loadUsersLanguages()`.

`Fluo.Services.Brightness`, `Fluo.Services.Computer` and `Fluo.Session`
provide the backlight devices and their brightness, what the device can do and
its power supply, and the shell's side of the session.
See [brightness](docs/architecture/brightness.md),
[computer](docs/architecture/computer.md) and
[the session](docs/architecture/session.md#fluosession).

### Try the nested desktop

In VS Code, open **Tasks: Run Task** and run **Fluo: Run compositor**. Fluo
opens a window on the host desktop and starts Quickshell on a private
connection. If Quickshell exits, Fluo restarts it with a growing delay, and
gives up after 5 restarts within a minute.

The nested compositor needs a graphical session with EGL support. When running
from the dev container, it needs access to the host display and working EGL.

### Run on a console

On a console, `fluo-compositor` drives the screen itself, with the tty backend,
and needs a login session on a seat that has consoles. Log in on a free
console, with systemd-logind running, and start the session:

```sh
fluo-session
```

or select Fluo in a display manager. Ctrl+Alt+F1 to F12 switch consoles.
`--backend=tty` and `--backend=winit` choose a backend, which is otherwise
`winit` when `WAYLAND_DISPLAY` or `DISPLAY` is set, and `tty` when not. See
[the tty backend](docs/architecture/tty-backend.md).

### Log in with greetd

`fluo-session --greeter` runs the login screen for greetd, from
`shell/greeter.qml`. See [the greeter](docs/architecture/greeter.md), which also
has how to try it in a window with `tools/mock-greetd.py`.

### Run from a terminal

Start the compositor from the repository root. It starts Quickshell from
`./shell`, or from `$FLUO_SHELL_PATH` if set.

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

[docs/architecture/session.md](docs/architecture/session.md) describes how the
session works, its D-Bus interfaces and its use of systemd and logind.

To open the settings application, on a module if you name one, with the
environment above and Fluid and `Liri.Settei` installed:

```sh
cargo run -p fluo-settings -- keyboard
```

[docs/architecture/settings.md](docs/architecture/settings.md) describes its
modules and how to open them over D-Bus.

[docs/architecture/portal.md](docs/architecture/portal.md) describes the
portal backend, which D-Bus activation starts, and how to run it from the
source tree.

[docs/architecture/greeter.md](docs/architecture/greeter.md) describes the login
screen for greetd.

[docs/architecture/tty-backend.md](docs/architecture/tty-backend.md) describes
the compositor's backends, how it takes control of its login session, and how
it handles screens, frames and console switches.

## Repository structure

| Directory | Component |
| --- | --- |
| `bin/compositor/` | Smithay compositor with a nested winit backend and a tty backend for real logins, window management, xdg-shell windows, wlr-layer-shell surfaces, and keyboard, pointer, and touch input. |
| `bin/session/` | Rust session manager: starts the compositor and applications, and works with systemd and logind. |
| `bin/portal/` | Rust backend for `xdg-desktop-portal`: the portals that need no dialogs, the access prompts and the application chooser. |
| `bin/settings/` | Settings application, `io.liri.Fluo.Settings`, written in Rust with a Fluid QML window, for phones and desktops. |
| `crates/xdg/` | Rust library for the freedesktop.org specifications the Fluo programs share, such as desktop entries. |
| `crates/logind/` | Rust library for systemd-logind, which all of Fluo's code that talks to it uses: its manager, login sessions and seats, session control, inhibitor locks, power actions and writing the backlight. |
| `crates/session-client/` | Rust library for the shell's side of the session: logging out and starting applications through `fluo-session`, and locking with logind. |
| `crates/shell-protocol/` | Rust bindings of `fluo_shell_v1`, the private protocol between the compositor and the shell (`protocols/`). |
| `crates/shell-client/` | Rust library for the shell's side of that protocol: what the compositor asks of the shell, such as showing the power menu. |
| `crates/dialogs/` | Rust library for the dialogs the shell shows for the portal: the private D-Bus service and the portal's side of it. |
| `crates/accounts/` | Rust library for AccountsService: the user accounts of the system, and changing them. |
| `crates/polkit/` | Rust library for polkit: whether the program is authorized for an action, and asking the user to authenticate. |
| `crates/power/` | Rust library that follows systemd-logind and UPower: what the device can do, its power source and lid. |
| `crates/backlight/` | Rust library for backlight devices: finding them, choosing one, and tracking them for the shell. |
| `crates/qml-plugin/` | What the QML modules share to be Qt plugins that Cargo builds. |
| `protocols/` | Wayland protocols private to Fluo. |
| `shell/` | Quickshell QML shell, and the greeter for greetd (`greeter.qml`). |
| `imports/` | QML modules written in Rust, such as `Fluo.Services.AccountsService`, `Fluo.Services.Polkit`, `Fluo.Session` and `Fluo.Compositor`. |
| `tests/` | Tests for the QML modules. |
| `wallpapers/` | Bundled light and dark wallpaper artwork. |
| `tools/` | Formatting script used by the coding agent hooks. |
| `xtask/` | `cargo xtask`: builds, tests and installs Fluo. |
| `docs/` | Design documentation, such as [the session](docs/architecture/session.md). |

The root `Cargo.toml` defines the Rust workspace, and `xtask/` builds and
installs what Cargo alone does not: the QML modules, shell and data files.

## Architecture

### Windows and decorations

Fluo asks clients that support `xdg-decoration` to leave decorations to the
compositor, and draws a Material Design 3 titlebar for them. Clients that ask
for their own decorations, or do not support the protocol, draw their own.
The `Window` type in `bin/compositor/src/window/` hides the difference from
the rest of the compositor; `surface.rs` there holds everything that depends on
the client's protocol.

| Input | Action |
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
| Ctrl+Alt+Backspace | End the session at once |
| Super+left drag, Super+right drag | Move, resize |
| Double click on a titlebar | Maximize or restore |

The keyboard shortcuts, other than Ctrl+Alt+Backspace, can be changed in the
settings: see [keybindings](docs/architecture/keybindings.md). When Fluo runs
nested, the host desktop may keep some of these shortcuts for itself.

### Shell design

The compositor launches Quickshell over a private Wayland socketpair and
restarts it when it exits. It will grant shell-only Wayland interfaces to that
connection. Applications use the regular Wayland listener.

## License

Fluo is licensed under [GPL-3.0-or-later](LICENSES/GPL-3.0-or-later.txt).
The README, build metadata, GitHub workflows, and editor and dev container
configuration are dedicated under
[CC0-1.0](LICENSES/CC0-1.0.txt). SPDX headers and [REUSE.toml](REUSE.toml)
record per-file licensing and attribution, including the Smithay example
code used in the compositor.
Run `reuse lint` to check licensing metadata locally. The REUSE workflow runs
the same check on pushes and pull requests.
