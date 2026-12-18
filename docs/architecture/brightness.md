<!--
SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
SPDX-License-Identifier: CC0-1.0
-->

# Brightness

`Fluo.Services.Brightness` (`imports/brightness/`) gives the shell the
backlight devices and their brightness. It replaces the C++ module of the same
name, and is the first QML import written in Rust, with
[cxx-qt](https://github.com/KDAB/cxx-qt). [Computer](computer.md) follows the
same design.

```qml
import Fluo.Services.Brightness

MD.Slider {
    visible: Brightness.available
    value: Brightness.value
    onMoved: Brightness.value = value
}
```

## What it exposes

`Brightness` is a singleton. Brightness values are normalized from 0 to 1.

| Member | Meaning |
| --- | --- |
| `devices` | Names of the backlight devices. |
| `device` | The device the next three use, which can be set. The preferred one by default. |
| `available`, `maximum`, `value` | Whether the device has a range, its raw maximum, and its brightness, which can be set. |
| `brightness(device)`, `maximumBrightness(device)`, `setBrightness(device, value)` | The same for any device. |
| `refresh()` | Reads the devices and their brightness again. |
| `brightnessChanged(device)` | A device changed, which is also announced by the property signals for the current one. |

The kernel does not tell when someone else changes the brightness, so the shell
calls `refresh()` when it shows something that depends on it, such as quick
settings. Without a backlight, `available` is `false` and the rest does nothing:
that is not an error.

## Where the logic lives

The module is only glue. `fluo-backlight` (`crates/backlight/`) does the work,
and the compositor uses it for the brightness keys:

- `Tracker` (`tracker.rs`) holds the devices, the selected one and what a read
  changed. It has no Qt in it, and its tests use fake sysfs trees.
- `Device` and `preferred` read devices and choose one: the device of the
  screen's connector, then firmware, platform and raw, as systemd orders them.
  The module has no screen to look at, so it takes the first by kind.
- `fluo_logind::brightness::Writer` (`crates/logind/`) writes through logind's
  `SetBrightness`, so no permission or udev rule is needed. The module creates
  it on the first write, so the system bus is not touched until then, and the
  call does not wait for a reply. Everything that talks to logind lives in
  `fluo-logind`.

A value is never written as 0, which turns some panels off.

## How it is built

Quickshell loads QML modules when a file imports them, so this one is a dynamic
plugin, not part of a binary. Cargo builds it as a `cdylib`, with two additions:

- The library is named after the plugin, `Fluo_Services_Brightness`, which is
  the URI with underscores and what cxx-qt writes into the `qmldir`.
- A Rust `cdylib` hides `qt_plugin_instance` and `qt_plugin_query_metadata_v2`,
  which Qt looks for, because rustc exports only Rust symbols. The build script
  renames the ones that moc generates, and `export_plugin!` defines them in
  Rust, calling those. Both are in `crates/qml-plugin/`.

`cargo xtask build` compiles the workspace, then assembles the module: it puts
the plugin next to the `qmldir` and `plugin.qmltypes` that cxx-qt-build writes
under `cxxqt/qml_modules/` in the Cargo target directory. The module ends up in
`qml/` below the profile's output directory, such as `target/release/qml/`, and
`cargo xtask install` puts it in `lib/qt6/qml/`.

Because the crate has no Rust test harness (it would need to link Qt), its logic
is tested in `fluo-backlight`, and `tests/brightness.rs` tests the
registration and the properties from QML. That crate drives a QML engine against
the built modules, so `cargo xtask test` runs it.

The next modules written in Rust do the same: a `cdylib` crate under `imports/`,
named after its URI, and an entry in `MODULES` in `xtask/src/main.rs`.
