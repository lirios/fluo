# Fluo

Fluo is the Liri desktop environment.

## Quick start

### Set up VS Code

Open the repository in VS Code with the **Dev Containers** extension and run
**Dev Containers: Reopen in Container**. The Fedora Rawhide image provides
Qt 6.12 or newer, Quickshell, and the Rust and C++ toolchains. VS Code installs
rust-analyzer, C/C++, CMake Tools, and Qt QML inside the container.

Build Fluo from the integrated terminal:

```sh
cmake -S . -B build -G Ninja
cmake --build build
```

Codex and Claude Code have project hooks that run Rust and QML formatters
after edits. Run the agents where Python 3, `rustfmt`, and `qmlformat`
(named `qmlformat-qt6` on Fedora) are available. In Codex, review and trust
the project hooks with `/hooks`.

### Install

Configure a release build and stage it under `stage/`:

```sh
cmake -S . -B build/release -G Ninja -DCMAKE_BUILD_TYPE=Release -DCMAKE_INSTALL_PREFIX=/usr/local
cmake --build build/release
DESTDIR="$PWD/stage" cmake --install build/release
```

CMake uses GNUInstallDirs. By default it installs the Rust binaries to
`bin/`, the Quickshell files to `share/fluo/shell/`, and the wallpapers to
`share/fluo/wallpapers/`, all under the configured prefix. The Quickshell
files run directly as QML.

After installing into a custom prefix, source the generated environment
script before launching Fluo from your terminal:

```sh
. build/release/prefix.sh
```

The script uses the prefix configured with `CMAKE_INSTALL_PREFIX` and adds
existing binary, library, Qt plugin, and QML import directories to this
shell's environment.

### Try the nested desktop

In VS Code, open **Tasks: Run Task** and choose a **Fluo** task. To run the
shell inside Fluo:

1. Run **Fluo: Run compositor**. Fluo opens a window on the host desktop and
   prints the name of its Wayland socket.
2. Run **Fluo: Run shell in nested compositor** and enter the printed socket
   name.

The nested compositor needs a graphical session with EGL support. When running
from the dev container, it needs access to the host display and working EGL.

### Run from a terminal

Start the compositor from the repository root:

```sh
cargo run -p fluo-compositor
```

In a second terminal, run the shell or a native Wayland app. Replace
`wayland-1` with the socket name printed by Fluo:

```sh
env -u WAYLAND_SOCKET WAYLAND_DISPLAY=wayland-1 quickshell -p ./shell
env -u WAYLAND_SOCKET WAYLAND_DISPLAY=wayland-1 foot
```

Run `quickshell -p ./shell` to try the shell directly in an existing Wayland
session with layer-shell support. The session manager and portal backend
currently provide starter entry points:

```sh
cargo run -p fluo-session
cargo run -p xdg-desktop-portal-fluo
```

## Repository structure

| Directory | Component |
| --- | --- |
| `bin/compositor/` | Smithay compositor with a nested winit backend, xdg-shell windows, wlr-layer-shell surfaces, and pointer and keyboard input. |
| `bin/session/` | Rust session manager. |
| `bin/portal/` | Rust backend for `xdg-desktop-portal`. |
| `shell/` | Quickshell QML shell. |
| `wallpapers/` | Bundled light and dark wallpaper artwork. |
| `tools/` | Formatting script used by the coding agent hooks. |

The root `Cargo.toml` defines the Rust workspace. The root `CMakeLists.txt`
coordinates building and installing the Rust binaries, shell, and wallpapers.

## Architecture

### Shell and portal design

The planned session has the compositor launch Quickshell over a private
Wayland socketpair. The compositor will grant shell-only Wayland interfaces
to that connection. Applications will continue to use the regular Wayland
listener. The quick-start commands use that listener today.

The portal backend will receive requests from `xdg-desktop-portal` over
D-Bus and ask Quickshell to show dialogs over a separate authenticated IPC
channel. The backend will relay dialog results and handle cancellation.
D-Bus registration and shell IPC are pending.

## License

Fluo is licensed under [GPL-3.0-or-later](LICENSES/GPL-3.0-or-later.txt).
The README, build metadata, GitHub workflows, and editor and dev container
configuration are dedicated under
[CC0-1.0](LICENSES/CC0-1.0.txt). SPDX headers and [REUSE.toml](REUSE.toml)
record per-file licensing and attribution, including the Smithay example
code used in the compositor.
Run `reuse lint` to check licensing metadata locally. The REUSE workflow runs
the same check on pushes and pull requests.
