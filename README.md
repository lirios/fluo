Fluo
====

[![License](https://img.shields.io/badge/license-GPLv3.0-blue.svg)](https://www.gnu.org/licenses/gpl-3.0.html)
[![GitHub issues](https://img.shields.io/github/issues/lirios/fluo.svg)](https://github.com/lirios/fluo/issues)
[![CI](https://github.com/lirios/fluo/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/lirios/fluo/actions/workflows/ci.yml)

Desktop environment for Liri, for phones and desktops.

## Dependencies

Compiler requirements:

* [Rust](https://www.rust-lang.org/) and Cargo, with support for the 2024 edition
* [gcc](https://gcc.gnu.org/) or [Clang](https://clang.llvm.org/), with C++ support

Qt >= 6.12 with at least the following modules is required:

* [qtbase](https://code.qt.io/cgit/qt/qtbase.git)
* [qtdeclarative](https://code.qt.io/cgit/qt/qtdeclarative.git)
* [qtshadertools](https://code.qt.io/cgit/qt/qtshadertools.git)
* [qtwayland](https://code.qt.io/cgit/qt/qtwayland.git)

The following libraries and tools are required to build, with their development
files:

* [pkg-config](https://www.freedesktop.org/wiki/Software/pkg-config/)
* [wayland](https://gitlab.freedesktop.org/wayland/wayland)
* [libxkbcommon](https://github.com/xkbcommon/libxkbcommon)
* [libxcrypt](https://github.com/besser82/libxcrypt)
* [libpulse](https://www.freedesktop.org/wiki/Software/PulseAudio/)
* [pango](https://gitlab.gnome.org/GNOME/pango)
* [cairo](https://gitlab.freedesktop.org/cairo/cairo), including cairo-gobject
* [libdrm](https://gitlab.freedesktop.org/mesa/drm)
* [libdisplay-info](https://gitlab.freedesktop.org/emersion/libdisplay-info),
  0.1 to 0.4
* [libinput](https://gitlab.freedesktop.org/libinput/libinput)
* [Mesa](https://gitlab.freedesktop.org/mesa/mesa), for EGL and GBM
* libudev, from [systemd](https://github.com/systemd/systemd)

The following are required at run time:

* [Quickshell](https://quickshell.org), with its polkit service
  (`Quickshell.Services.Polkit`)
* [fluid](https://github.com/lirios/fluid)
* For sound, [PipeWire](https://pipewire.org) with pipewire-pulse; the Sound
  settings also work with PulseAudio
* [settei](https://github.com/lirios/settei), which also provides
  `settei-compile-schemas` to compile the settings schemas at installation
* [AccountsService](https://gitlab.freedesktop.org/accountsservice/accountsservice),
  [polkit](https://gitlab.freedesktop.org/polkit/polkit),
  [UPower](https://gitlab.freedesktop.org/upower/upower) and systemd-logind
* Optionally, for power profiles,
  [power-profiles-daemon](https://gitlab.freedesktop.org/upower/power-profiles-daemon)
  or `tuned-ppd`

## Installation

```sh
cargo xtask build
sudo -E cargo xtask install --no-build # use sudo if necessary
```

The default installation prefix is `/usr/local`.

You can also append the following options to both commands:

* `--prefix /path/to/prefix` (or `PREFIX`): Installation prefix.
* `--bindir`: Programs (default: `bin`).
* `--libexecdir`: The portal backend (default: `libexec`).
* `--libdir`: Libraries (default: `lib` or `lib64`, as CMake's GNUInstallDirs
  chooses).
* `--qmldir`: QML modules (default: `<libdir>/qt6/qml`).
* `--datadir`: The shell, wallpapers, settings schemas and desktop files
  (default: `share`).
* `--systemd-user-unit-dir`: systemd user units (default: `lib/systemd/user`).
* `--destdir /path/to/dir` (or `DESTDIR`): Staging directory for packaging.

`--no-build` keeps cargo from building as root. Without it, `install` builds
first.

`fluo-session` adds the prefix to the environment of the session. To run Fluo's
other programs from a terminal outside it, after installing into a custom
prefix, source the generated script:

```sh
. target/release/prefix.sh
```

## Licensing

Licensed under the terms of the GNU General Public License version 3 or,
at your option, any later version.

The README, build metadata, GitHub workflows, and editor and dev container
configuration are dedicated under CC0-1.0. SPDX headers and
[REUSE.toml](REUSE.toml) record per-file licensing and attribution.

## Notes

### Development container

Open the repository in VS Code with the **Dev Containers** extension and run
**Dev Containers: Reopen in Container**. The Fedora Rawhide image has the
compilers, Qt and Quickshell.

For a debug build, run `cargo xtask build --debug`.

### Tests

```sh
cargo xtask test --debug # QML modules, on a private D-Bus bus
cargo test               # Rust crates
```

The audio tests run a sound server of their own, and are skipped without
PipeWire, WirePlumber, pipewire-pulse and the PulseAudio utilities.

### Documentation

* [Development](docs/development.md): running Fluo from the source tree, on a
  console or with greetd.
* [Architecture](docs/architecture/overview.md): the repository structure and
  how each component works.
