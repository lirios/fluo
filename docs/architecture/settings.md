<!--
SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
SPDX-License-Identifier: CC0-1.0
-->

# Settings

`fluo-settings` (`bin/settings/`), application id `io.liri.Fluo.Settings`, is
the settings application of Fluo. It is a Rust program whose window is QML,
built with [Fluid](https://github.com/lirios/fluid) and compiled into its
resources. It needs Fluid and `Liri.Settei` at run time, and Fluo's QML modules
and settings schemas installed.

## Layout

The list of modules and the selected module show side by side in windows at
least 840 wide, the Material 3 "expanded" width. Narrower windows show one of
the two: the list, or the module with a back button in its app bar (Escape and
the Back key work too). Resizing keeps the selected module and its page.

The pages need Fluid's `ListItem` with `first`, `last` and `highlighted`.

## Modules

| Id | Module | Backend |
| --- | --- | --- |
| `background` | Background | `io.liri.fluo.background` |
| `dock` | Dock | `io.liri.fluo.shelf` |
| `locale` | [Region & Language](#region--language) | `io.liri.fluo.locale`, `locale -a` and localed |
| `displays` | Arrangement, resolution, refresh rate, scale and orientation of the screens, and brightness | [`Fluo.Services.Screens`](outputs.md#from-the-settings), `Fluo.Services.Brightness` |
| `sound` | Output and input devices, volume of applications up to 150%, and sound card profiles | [`Fluo.Services.Audio`](audio.md) |
| `keyboard` | Layouts and key repeat | `io.liri.fluo.peripherals.keyboard` and XKB's `evdev.lst` |
| `pointer` | Mouse and touchpad | `io.liri.fluo.peripherals.mouse` and `.touchpad` |
| `power` | Idling, power button, lid, power profile and batteries | `io.liri.fluo.power`, `Fluo.Services.Computer`, `Fluo.Services.Brightness` |
| `users` | [User accounts](#users) | `Fluo.Services.AccountsService`, `Fluo.Services.Polkit` |
| `about` | This device | Qt's `SystemInformation` |

Each module has its own folder, `bin/settings/qml/Modules/<Name>/`, with its
page, `<Name>Module.qml`, and the components that only it uses. The kinds of
rows, and the components that several modules use, are in `qml/Components/`.

To add a module, create its folder and add its id to `qml/ModuleRegistry.qml`,
`src/modules.rs` and the actions of
`data/applications/io.liri.Fluo.Settings.desktop.in`. A test checks that the
three agree.

## Users

The module lists the current account and the others, and opens one of them, or
a form for a new one, over the list. It changes the picture, account type,
automatic login, full name, email and password, and removes any account but the
current one, keeping or deleting its files.

Changing another account, and adding or removing one, needs authorization from
polkit (`org.freedesktop.accounts.user-administration`), so those settings are
disabled until the user presses Unlock, in the app bar or above the page, and
authenticates, as in the old Liri settings. The picture, name and email of your
own account are not locked. [Polkit](polkit.md#locking-a-page) says how. A new account gets its password, or the choice to set one at
the next login or to have none, in a second request once it exists. A QML
singleton, `UserCreator`, holds it until then, so that leaving the module while
polkit asks does not leave the account without one.

A page that has settings to lock gives `ModulePage` its `authorization`, an
`AuthorizedAction`, and reads `unlocked` to enable them.

A page whose changes are applied together gives `ModulePage` a `primaryAction`,
which floats over the settings as a FAB while it is visible, and `actions` for the
app bar, such as discarding the changes. `errorMessage` shows below the title.

A module with such pages has `subpage` and `closeSubpage()`, so that Escape and
the Back key leave the page first.

## Displays

[Screens](outputs.md#from-the-settings) has how the module sets the screens up, and
how they [show their names](outputs.md#which-screen-is-which) while it is open.

## Region & Language

The module sets the two keys of `io.liri.fluo.locale`: the language, for
messages, and the formats, for dates, times, numbers, currency and
measurements. [`fluo-session`](session.md#locale) turns them into the `LANG` and
`LC_*` variables of the applications it starts, so a change reaches the
applications started afterwards, which the page says.

Each setting opens a page over the module's, as in Users, with the system
default first and the locales below it. Picking one stores it at once, and
picking the system default stores nothing, so localed's locale applies. The
Formats page also shows how the locale writes a date, a time, a number, the
currency and the measurement system.

- **Locales:** those that glibc has installed in UTF-8, from `locale -a`,
  because a locale that is not installed makes applications fall back to `C`.
  Without `locale` the pages say that none are installed.
- **Names:** the language and territory in the locale's own language, from Qt,
  so that anyone finds theirs. The search also takes the code.
- **System default:** `LANG` of `org.freedesktop.locale1`, read when the module
  opens.

Changing the locale of the system, which localed does, is not part of the
module.

## Opening a module

From the command line:

```sh
fluo-settings              # the list
fluo-settings keyboard     # a module
fluo-settings --list-modules
```

Over D-Bus, the application is `io.liri.Fluo.Settings` on the session bus, with
the [`org.freedesktop.Application`][spec] interface at
`/io/liri/Fluo/Settings`:

| Call | Effect |
| --- | --- |
| `Activate` | Shows the window |
| `ActivateAction("open-module", [id], …)` | Opens a module |
| `ActivateAction(id, [], …)` | The same, as the actions of the desktop file are called |
| `Open` | Shows the window: the application opens no files |

An unknown action or module is an `InvalidArgs` error.

```sh
gdbus call --session --dest io.liri.Fluo.Settings \
  --object-path /io/liri/Fluo/Settings \
  --method org.freedesktop.Application.ActivateAction \
  open-module "[<'power'>]" "{}"
```

[spec]: https://specifications.freedesktop.org/desktop-entry-spec/latest/dbus.html

## Activation

The desktop file has `DBusActivatable=true`, so `fluo-session` and other
launchers call the application over D-Bus. The bus starts it with
`fluo-settings --dbus-service`, which shows nothing until the first call and
quits after 30 seconds without one. It has no systemd unit.

There is one instance. A second `fluo-settings` forwards its module and
activation token to the first and exits. Without a session bus the application
runs on its own.

An activated service does not inherit a terminal's environment, so the
application also looks for QML modules where they are installed, after the
directories of `QML_IMPORT_PATH`.

## Limits

- Fluo's compositor does not implement `xdg-activation`, so asking a window
  that is already open for another module switches to it but may not raise it.
- Keyboard shortcuts, XKB variants and options, and pinned applications cannot
  be changed yet.
- The language and formats do not change applications that are already running.
- Without a GPU, account pictures show square.
- There is nothing for networks or Bluetooth.
