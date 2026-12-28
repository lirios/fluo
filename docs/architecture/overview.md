<!--
SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
SPDX-License-Identifier: CC0-1.0
-->

# Overview

Fluo is a Wayland compositor, a shell that runs in Quickshell, and the programs
and QML modules around them.

## Repository structure

| Directory | Component |
| --- | --- |
| `bin/compositor/` | Smithay compositor with a nested winit backend and a tty backend for real logins, window management, xdg-shell windows, wlr-layer-shell surfaces, and keyboard, pointer, and touch input. |
| `bin/session/` | Rust session manager: starts the compositor and applications, and works with systemd and logind. |
| `bin/portal/` | Rust backend for `xdg-desktop-portal`: the portals that need no dialogs, and those whose dialogs the shell shows. |
| `bin/settings/` | Settings application, `io.liri.Fluo.Settings`, written in Rust with a Fluid QML window, for phones and desktops. |
| `crates/xdg/` | Rust library for the freedesktop.org specifications the Fluo programs share, such as desktop entries. |
| `crates/logind/` | Rust library for systemd-logind, which all of Fluo's code that talks to it uses: its manager, login sessions and seats, session control, inhibitor locks and what they hold back, power actions and writing the backlight. |
| `crates/session-client/` | Rust library for the shell's side of the session: logging out and starting applications through `fluo-session`, who holds back logging out or sleep, and locking with logind. |
| `crates/shell-protocol/` | Rust bindings of `fluo_shell_v1`, the private protocol between the compositor and the shell (`protocols/`). |
| `crates/shell-client/` | Rust library for the shell's side of that protocol: what the compositor asks of the shell, such as showing the power menu. |
| `crates/dialogs/` | Rust library for the dialogs the shell shows for the portal: the private D-Bus service and the portal's side of it. |
| `crates/accounts/` | Rust library for AccountsService: the user accounts of the system, and changing them. |
| `crates/polkit/` | Rust library for polkit: whether the program is authorized for an action, and asking the user to authenticate. |
| `crates/audio/` | Rust library for PulseAudio and pipewire-pulse: sound devices, application streams and sound cards, and their settings. |
| `crates/screens/` | Rust library for setting up the screens: a client of `wlr-output-management`, and the arrangement being edited. |
| `crates/screen-labels/` | Rust library for the names that the shell shows on the screens while the settings ask for it: both sides of the D-Bus service. |
| `crates/power/` | Rust library that follows systemd-logind, UPower and the power profiles: what the device can do, its power source, lid and batteries. |
| `crates/backlight/` | Rust library for backlight devices: finding them, choosing one, and tracking them for the shell. |
| `crates/qml-plugin/` | What the QML modules share to be Qt plugins that Cargo builds. |
| `protocols/` | Wayland protocols private to Fluo. |
| `shell/` | Quickshell QML shell, and the greeter for greetd (`greeter.qml`). |
| `imports/` | QML modules written in Rust, such as `Fluo.Services.AccountsService`, `Fluo.Services.Polkit`, `Fluo.Session` and `Fluo.Compositor`. |
| `tests/` | Tests for the QML modules. |
| `wallpapers/` | Bundled light and dark wallpaper artwork. |
| `tools/` | Formatting script used by the coding agent hooks. |
| `xtask/` | `cargo xtask`: builds, tests and installs Fluo. |
| `docs/` | [Architecture](.) and [development](../development.md) documentation. |

The root `Cargo.toml` defines the Rust workspace, and `xtask/` builds and
installs what Cargo alone does not: the QML modules, shell and data files.

## QML modules

`imports/` holds Fluo's QML modules, one per subdirectory, written in Rust with
[cxx-qt](https://github.com/KDAB/cxx-qt). Cargo builds them and they need
`qmake` from Qt. `cargo xtask build --debug` assembles them in
`target/debug/qml/`, and they are installed to `lib/qt6/qml/` (`lib64` on some
distributions). The shell imports them, so build them before running it from the
source tree, and add `target/debug/qml/` to `QML_IMPORT_PATH`. The VS Code tasks
do this already.

| Module | Provides |
| --- | --- |
| `Fluo.Services.AccountsService` | The user accounts: see [accounts](accounts.md) |
| `Fluo.Services.Polkit` | `AuthorizedAction`, a lock for a polkit action: see [polkit](polkit.md#locking-a-page) |
| `Fluo.Services.Audio` | Sound devices, application streams and sound cards: see [audio](audio.md) |
| `Fluo.Services.Brightness` | The backlight devices and their brightness: see [brightness](brightness.md) |
| `Fluo.Services.Screens` | The screens and how they are set up: see [screens](outputs.md#from-the-settings) |
| `Fluo.Services.Computer` | What the device can do, its power supply, batteries and power profiles: see [computer](computer.md) |
| `Fluo.ScreenLabels` | Whether to show the names of the screens on them, and asking for it: see [screens](outputs.md#which-screen-is-which) |
| `Fluo.Session` | The shell's side of the session: see [the session](session.md#fluosession) |
| `Fluo.Compositor` | What the compositor asks of the shell: see [the shell link](shell-link.md) |

## Components

- [The compositor](compositor.md): windows, the shell process, input devices, idling and power keys
- [The tty backend](tty-backend.md): running on a console
- [Screens](outputs.md): several screens, setting them up, and simulating them
- [The shell link](shell-link.md): the protocol between the compositor and the shell
- [Keybindings](keybindings.md): keyboard shortcuts
- [Polkit](polkit.md): the shell's authentication agent, and locking pages
- [The on-screen display](osd.md): feedback for the volume and brightness keys
- [Media players](media.md): the controls in quick settings and the media keys
- [Audio](audio.md): the sound server, for the Sound settings
- [The session](session.md): `fluo-session`, its D-Bus interfaces, systemd, logind and locking
- [The greeter](greeter.md): the login screen for greetd
- [The portal](portal.md): the backend for `xdg-desktop-portal`
- [Settings](settings.md): the settings application
