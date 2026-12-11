<!--
SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
SPDX-License-Identifier: CC0-1.0
-->

# Portal

`xdg-desktop-portal-fluo` (`bin/portal/`) is Fluo's backend for
[xdg-desktop-portal](https://flatpak.github.io/xdg-desktop-portal/). It
replaces [xdg-desktop-portal-liri](https://github.com/lirios/xdg-desktop-portal-liri),
but shares no code with it. It is written from the
`org.freedesktop.impl.portal.*` specifications.

It implements the portals that need no user interface. The ones that need
dialogs will come from the shell, and until then xdg-desktop-portal takes them
from another backend.

## Starting

Nothing starts the backend by hand. xdg-desktop-portal asks for
`org.freedesktop.impl.portal.desktop.fluo` on the session bus, and D-Bus
activation starts it:

- **With the systemd user manager**, the D-Bus service names
  `xdg-desktop-portal-fluo.service`. That unit is `Type=dbus`, runs only
  inside `graphical-session.target`, and stops with it.
- **Without systemd**, including a nested session on its own bus, dbus-daemon
  runs the `Exec=` of the D-Bus service.

The binary is installed in `libexec/`. It gets its environment from what
fluo-session publishes: `WAYLAND_DISPLAY`, the XDG directories and the locale.
See [the session](session.md#publishing).

This is how GNOME, KDE, Hyprland and COSMIC start their backends. COSMIC used
to have its session spawn the portal with a privileged Wayland socket, and
dropped that in 2025. The backend needs no privileged Wayland interface, so
neither the session nor the shell has to start it.

`--replace` takes the name from a running backend, which then exits. Without
it, a second backend exits with an error.

## Choosing the backend

| File | Installed in | Content |
| --- | --- | --- |
| `fluo.portal` | `share/xdg-desktop-portal/portals` | The bus name, and only the interfaces this backend implements |
| `fluo-portals.conf` | `share/xdg-desktop-portal` | `default=fluo;gtk;` when `XDG_CURRENT_DESKTOP` is `Fluo` |
| `org.freedesktop.impl.portal.desktop.fluo.service` | `share/dbus-1/services` | D-Bus activation |
| `xdg-desktop-portal-fluo.service` | the systemd user unit directory | The unit |

For each interface, xdg-desktop-portal takes the first backend in
`fluo-portals.conf` that implements it. Fluo's comes first, and the GTK
backend fills in the rest when it is installed. Besides the dialogs, the GTK
backend provides `Access`. Without an Access backend, xdg-desktop-portal does
not offer the Background, Wallpaper, Camera and Location portals at all.

**Where xdg-desktop-portal looks:**

- **`.portal` files:** since 1.20.1 under `$XDG_DATA_HOME` and
  `$XDG_DATA_DIRS`. Older versions only look in their own data directory, so
  a prefix other than theirs needs `XDG_DESKTOP_PORTAL_DIR`.
- **`portals.conf`:** the config directories, then the data directories.
- **`XDG_DESKTOP_PORTAL_DIR`** replaces every one of those directories, for
  the configuration too.

## Interfaces

Every object is at `/org/freedesktop/portal/desktop`. Errors are
`org.freedesktop.portal.Error.*`.

| Interface | Version | Backed by |
| --- | --- | --- |
| `Background` | | The compositor's `wlr-foreign-toplevel-management` |
| `Email` | | MIME associations and `io.liri.Fluo.Launcher` |
| `Inhibit` | | logind inhibitor locks |
| `Notification` | 2 | The shell's `org.freedesktop.Notifications` |
| `Settings` | 1 | Settei |
| `Wallpaper` | | Settei |

### Background

**`GetAppState`** lists each application with a window. The state is 2 when
one of its windows is activated, and 1 otherwise. An application with no
window is left out, which the specification reads as running in the
background.

**Window tracking:** a thread of its own binds
`zwlr_foreign_toplevel_manager_v1` with wayland-client. smithay-client-toolkit
only wraps `ext-foreign-toplevel-list`, which has no activated state, and
cosmic-client-toolkit needs COSMIC's protocols for it. Without a Wayland
connection the list stays empty.

**`RunningApplicationsChanged`** is emitted when the list changes.

**`NotifyBackground`** answers at once with `result` 2, which allows this
instance. Asking the user is a dialog for the shell.

**`EnableAutostart`** is not implemented. It is deprecated, and
xdg-desktop-portal writes autostart files itself.

### Email

**The URI:** `ComposeEmail` builds a `mailto:` URI, as RFC 6068 describes,
from `address`, `addresses`, `cc`, `bcc`, `subject` and `body`. Each
attachment becomes an `attachment=` field, which mail clients read. Values
are percent-encoded, so no option can add fields of its own.

**The client:** it is the handler for `x-scheme-handler/mailto`, found with
`fluo_xdg::mime_apps`. The candidates come in this order:

1. `[Default Applications]`
2. `[Added Associations]`
3. `mimeinfo.cache`

They are read from `fluo-mimeapps.list` and `mimeapps.list` in the config
directories, then in the `applications` data directories. `[Removed
Associations]` hides those of less important files, and IDs that are not
installed are skipped.

**Starting it:** the backend asks fluo-session's
`io.liri.Fluo.Launcher.LaunchApplication`, so the client gets the session's
environment and a scope of its own, instead of living in the portal's
service. A candidate the launcher does not find is skipped for the next. The
response is 2 when no candidate starts, or when the launcher is not on the
bus.

### Inhibit

**`Inhibit`** takes one logind lock in `block` mode, through `fluo-logind`:

- flag 4 (suspend) becomes `sleep`, and flag 8 (idle) becomes `idle`
- *who* is the application ID, and *why* is the `reason` option

Logging out (1) and switching users (2) have no lock in Fluo, so those flags
are ignored.

**The request:** each call exports `org.freedesktop.impl.portal.Request` at
its handle. `Close` releases the lock and removes the object. If the caller,
xdg-desktop-portal, leaves the bus without closing, its locks are released
too.

**`CreateMonitor`** and `QueryEndResponse` are not implemented: fluo-session
has no query-end phase to report.

### Notification

**`AddNotification`** sends the notification to
`org.freedesktop.Notifications`, which the shell runs:

| Portal | Notification server |
| --- | --- |
| `title` | summary |
| `body` | body, escaped when the server reads markup |
| `markup-body` | body, when there is no `body`. Servers without `body-markup` get it without tags |
| `priority` | `urgency`: `low` 0, `normal` and `high` 1, `urgent` 2. Only urgent ones get past Do Not Disturb |
| `icon`, `themed` | `app_icon`, the first name |
| `icon`, `file-descriptor` | `image-path`, a copy in `$XDG_RUNTIME_DIR/xdg-desktop-portal-fluo/` |
| `sound` | `suppress-sound` for `silent`, `sound-file` for a file descriptor |
| `display-hint` | `transient`, and `resident` for `persistent`. `show-as-new` closes the old notification instead of replacing it |
| `category` | `category`, as it is |
| the application | `desktop-entry`, and the desktop entry's name as `app_name` |

The copies of icons and sounds go away with the notification, and the
directory is emptied when the backend starts. An application that reuses an
ID updates its notification. `RemoveNotification` closes it.

**Actions:** each button with a label and an action becomes an action. The
notification itself always has a `default` one: `default-action` if the
application gave one. Otherwise clicking it brings the application to the
front.

**When the user takes an action:**

- **`app.` actions** go to the application's `org.freedesktop.Application`
  with `ActivateAction`, which also starts a D-Bus activatable application.
- **The implicit default** calls `Activate`.
- **Anything else**, or an application that is not on the bus, comes back as
  the portal's `ActionInvoked`. Its parameter is the target, if there is one,
  then the platform data when there is an activation token.

The server's `ActivationToken` provides the token, passed as
`activation-token` and `desktop-startup-id`.

`SupportedOptions` is empty: no category or button purpose is treated
specially.

### Settings

**The namespaces** are the Settei schemas whose IDs start with
`io.liri.fluo.`. Other schemas stay private.

- **`ReadAll`:** an empty list, or an empty string in it, matches every
  namespace. A trailing `*` matches the rest of a name.
- **`Read`:** an unknown namespace or key is
  `org.freedesktop.portal.Error.NotFound`, which xdg-desktop-portal skips
  quietly when it asks every backend.
- **Values:** Settei's types become `b`, `i`, `u`, `x`, `t`, `d`, `s` and
  `as`. Colors and enum nicks are strings.
- **`SettingChanged`** follows Settei's change notifications.

`org.freedesktop.appearance` is not provided, because Fluo has no setting for
it yet.

### Wallpaper

**`SetWallpaperURI`** writes the URI to `picture-url` in
`io.liri.fluo.background`, and sets `mode` to `wallpaper`. The lock screen
draws the same background, so `set-on` makes no difference.

**Previews:** a preview is a dialog. When `show-preview` is true the response
is 2, and nothing changes. xdg-desktop-portal takes the preview as the user's
consent, so the picture is never applied unseen.

## Not implemented

These are not exported, so xdg-desktop-portal takes them from the next
backend in `fluo-portals.conf`.

| Interfaces | Why |
| --- | --- |
| Access, Account, AppChooser, FileChooser, Print, DynamicLauncher | They show dialogs, which the shell will provide |
| Screenshot, ScreenCast, RemoteDesktop, InputCapture, Clipboard, GlobalShortcuts | fluo-compositor has no capture or input protocols for them yet |
| Lockdown | Fluo has no lockdown settings. Without a backend nothing is locked down, which is the same |

## Dialogs from the shell

How the backend will ask Quickshell for dialogs is still open. The closest
precedent is GNOME:

- The interactive screenshot UI belongs to gnome-shell, and
  xdg-desktop-portal-gnome reaches it over D-Bus.
- gnome-shell accepts the call only from the portal's well-known bus name.

A D-Bus interface owned by the shell, with the same check, fits Fluo too. The
backend would also have to relay the dialog's result, and cancel the dialog
when xdg-desktop-portal closes the request.

## Development

Inside a nested session, from a Fluo terminal, run a backend from the source
tree in place of the installed one:

```sh
cargo run -p xdg-desktop-portal-fluo -- --replace
```

`cargo test -p xdg-desktop-portal-fluo` runs it on a private bus against
mocks of:

- the notification server
- the launcher
- logind
- an application

The tests are skipped without `dbus-daemon`.

## Current limits

- **Dialogs:** the interfaces above, and Wallpaper previews, wait for the
  shell.
- **`NotifyBackground`** never asks the user.
- **Inhibit** cannot hold back logging out or switching users.
- **Email** ignores `activation_token`, because the launcher takes none.
