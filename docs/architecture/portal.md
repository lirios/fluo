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

It implements the portals that need no user interface, and the ones whose
dialogs the shell shows, which so far are `Access`, `Account`, `AppChooser`,
`DynamicLauncher`, `Usb`, the question of `Background` and the preview of
`Wallpaper`.
xdg-desktop-portal takes the others from another backend.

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

## Who may call it

Only xdg-desktop-portal. Every method of every interface, `Request.Close`
included, fails with `org.freedesktop.portal.Error.NotAllowed` for anybody
else, and so does setting a property, with `AccessDenied`. Sandboxed applications never reach the backend anyway: this keeps other
programs of the user from using it to open dialogs, set the wallpaper or hold
inhibitors.

The backend checks which program the caller runs, not the bus name it owns,
which any program can claim. It takes `xdg-desktop-portal` in `/usr/libexec`,
`/usr/lib` or `/usr/local/libexec`. Where it is installed elsewhere,
`FLUO_XDG_DESKTOP_PORTAL_PATH` names it, in the environment of the build or of
the backend. As with the [dialog service](#the-service), this does not stop a
program that loads code of its own into the real xdg-desktop-portal, or starts
the backend with an environment of its own.

## Choosing the backend

| File | Installed in | Content |
| --- | --- | --- |
| `fluo.portal` | `share/xdg-desktop-portal/portals` | The bus name, and only the interfaces this backend implements |
| `fluo-portals.conf` | `share/xdg-desktop-portal` | `default=fluo;gtk;` when `XDG_CURRENT_DESKTOP` is `Fluo`, and who provides `Secret` |
| `org.freedesktop.impl.portal.desktop.fluo.service` | `share/dbus-1/services` | D-Bus activation |
| `xdg-desktop-portal-fluo.service` | the systemd user unit directory | The unit |

For each interface, xdg-desktop-portal takes the first backend in
`fluo-portals.conf` that implements it. Fluo's comes first, and the GTK
backend fills in the rest when it is installed. Fluo provides `Access`, so
that xdg-desktop-portal offers the Background, Wallpaper, Camera and Location
portals without another backend: without an Access backend it does not offer
them at all.

The `Secret` portal is the keyring's job, and the GTK backend does not provide
it, so `fluo-portals.conf` names `oo7-portal`. It has to be installed, and the
keyring unlocked, for sandboxed applications to get a secret.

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
| `Access` | | A dialog of the shell's |
| `Account` | | AccountsService and a dialog of the shell's |
| `AppChooser` | | A dialog of the shell's |
| `Background` | | The compositor's `wlr-foreign-toplevel-management` and a dialog of the shell's |
| `DynamicLauncher` | 1 | A dialog of the shell's |
| `Email` | | MIME associations and `io.liri.Fluo.Launcher` |
| `Inhibit` | | logind inhibitor locks, fluo-session and the session's `LockedHint` |
| `Lockdown` | | Settei |
| `Notification` | 2 | The shell's `org.freedesktop.Notifications` |
| `Settings` | 1 | Settei |
| `Usb` | 1 | A dialog of the shell's |
| `Wallpaper` | | Settei, and a dialog of the shell's for previews |

### Access

**`AccessDialog`** asks the user to allow or deny something, such as the use of
the camera, in a [dialog of the shell's](#dialogs-from-the-shell).

| Option | Use |
| --- | --- |
| `deny_label`, `grant_label` | The labels of the two buttons, which are Deny and Allow by default |
| `icon` | An icon above the title |
| `choices` | A check box for each yes or no choice, and radio buttons for the others. The results have what was picked, when access is granted |
| `modal` | Ignored: the shell's dialogs are always modal |

The parent window is ignored too: the dialog belongs to no window.

**The request:** the call exports `org.freedesktop.impl.portal.Request` at its
handle while the dialog is up.

**The dialog** is one of the [portal's dialogs](#the-dialogs). Deny has the
focus, and Allow is the answer that waits half a second.

### Account

**`GetUserInformation`** shows the user's name and picture, and the
application's `reason`, and asks whether to share them. When they are, the
results are `id`, the user name, `name`, the real name, and `image`, the URI of
the picture.

They come from AccountsService, through `fluo-accounts`. Without it, the name
is that of the password database, as `getent` reads it, and `image` is empty.

### AppChooser

**`ChooseApplication`** asks which application to open something with, in a
[dialog of the shell's](#dialogs-from-the-shell). xdg-desktop-portal gives the
desktop file IDs to choose from, and starts the chosen application itself.

The dialog lists the applications with their names and icons, which the shell
reads from the desktop entries, under the file name or the URI. An ID with no
entry is listed as it is. `last_choice` is highlighted and has the focus, so
that Return picks it again; otherwise Cancel has the focus. Picking waits half
a second, like Allow.

**`UpdateChoices`** replaces the list of an open dialog. A choice that is taken
away while the user picks it ends the request with response 2.

**Left out:** the `modal` and `content_type` options, the parent window and
activation tokens. Fluo's compositor has no activation protocol, so no
`activation_token` is returned.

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

**`NotifyBackground`** asks whether an application may run without a window,
with a choice of *Allow* or *Don't allow*. The `result` is 1 or 0, which
xdg-desktop-portal remembers, and it kills an application that is not allowed.
Dismissing the dialog, or having no shell to show it, is 2, which allows this
instance only: a key press never gets an application killed.

**`EnableAutostart`** is not implemented. It is deprecated, and
xdg-desktop-portal writes autostart files itself.

### DynamicLauncher

**`PrepareInstall`** asks the user to confirm a launcher that an application
installs, such as a web application from a browser. The dialog shows its icon,
its name, which can be changed unless `editable_name` is false, and for a web
application its address. The results are the `name` and the `icon`.
xdg-desktop-portal writes the desktop entry. `SupportedLauncherTypes` is 3,
applications and web applications.

The icon comes as bytes, which the shell reads from a copy in
`$XDG_RUNTIME_DIR/xdg-desktop-portal-fluo/`.

**`RequestInstallToken`** answers 2: no application may install launchers
without asking.

**Left out:** the `modal` and `editable_icon` options and the parent window.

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

**`Inhibit`** takes logind locks, through `fluo-logind`, and holds back the end
of the session:

| Flag | Becomes |
| --- | --- |
| 1, logging out, and 2, switching users | An inhibitor of fluo-session's: see [holding back a logout](session.md#holding-back-a-logout). Without fluo-session it is ignored |
| 4, suspend | A `sleep` [weak lock](session.md#locking) |
| 8, idle | An `idle` lock in `block` mode |

*Who* is the application ID, and *why* is the `reason` option.

**The request:** each call exports `org.freedesktop.impl.portal.Request` at
its handle. `Close` releases what it holds and removes the object. If the
caller, xdg-desktop-portal, leaves the bus without closing, that is released
too.

**`CreateMonitor`** exports `org.freedesktop.impl.portal.Session` at the
session handle. `StateChanged` then says, once after the call and each time one
of them changes:

- `screensaver-active`: whether the screen is locked, which follows the
  `LockedHint` of the login session
- `session-state`: 1, running, 2, query end, or 3, ending

A monitor lasts until `Close`, or until the caller leaves the bus.

**Query end:** with the first monitor, the backend becomes a client of
fluo-session's [query end](session.md#query-end). When asked, it passes state 2
on, and answers once every monitor there was has called `QueryEndResponse` or
is gone. Without monitors it answers at once.

The login session is that of `XDG_SESSION_ID`. The backend does not get that
variable from fluo-session, so it asks logind for the session it shows for the
user. In a nested session, that is the host's.

### Lockdown

The read-write properties, `disable-printing`, `disable-save-to-disk`,
`disable-application-handlers`, `disable-location`, `disable-camera`,
`disable-microphone` and `disable-sound-output`, are the keys of the same names
in `io.liri.fluo.lockdown`. All are off by default. xdg-desktop-portal reads
them and refuses what they take away, and `PropertiesChanged` follows the
settings. Only xdg-desktop-portal may set them.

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

### Usb

**`AcquireDevices`** asks which devices an application may use, with a check box
for each, labelled with the vendor and model that udev knows. All are checked at
first. The result is the checked ones, with their access options, and
allowing none of them is response 1. xdg-desktop-portal finds and opens the
devices.

### Wallpaper

**`SetWallpaperURI`** writes the URI to `picture-url` in
`io.liri.fluo.background`, and sets `mode` to `wallpaper`. The lock screen
draws the same background, so `set-on` makes no difference.

**Previews:** when `show-preview` is true, a dialog shows the picture, and it
is applied only when the user agrees. xdg-desktop-portal takes the preview as
the user's consent, so a picture is never applied unseen: without a shell the
response is 2. So it is for a URI that is not `file:`, as the shell fetches
nothing from the network.

## Dialogs from the shell

The backend has no user interface: it asks the shell for dialogs, over D-Bus on
the session bus. The [shell link](shell-link.md) is no way there, as the
backend starts through D-Bus activation and gets no privileged connection.
GNOME does the same: gnome-shell has the screenshot UI, and
xdg-desktop-portal-gnome reaches it over D-Bus.

### The service

| | |
| --- | --- |
| Bus name and interface | `io.liri.Fluo.Dialogs` |
| Object | `/io/liri/Fluo/Dialogs` |

| Method | Meaning |
| --- | --- |
| `AccessDialog(u id, (ssssssssssa(ssa(ss)s)) request) -> (u response, a(ss) choices)` | Ask the user to allow or deny something |
| `ChooseApplication(u id, (sassss) request) -> (u response, s choice)` | Ask the user to pick an application |
| `InstallLauncher(u id, (ssssb) request) -> (u response, s name)` | Ask the user to confirm a launcher, and its name |
| `UpdateChoices(u id, as choices)` | Offer other applications in that dialog |
| `Close(u id)` | Take the dialog of a request down, which ends it |

`AccessDialog` serves more than the Access portal. For the others, the `kind`
of the request says what is asked, and the shell writes the title and the text,
so that they are translated:

| `kind` | What the request carries |
| --- | --- |
| empty | The title, subtitle and body of the Access portal |
| `account` | The user's name as `subject`, their picture as `image`, and the reason as `body` |
| `background` | The application's name as `subject`, and one choice between `allow` and `forbid` |
| `usb` | The devices, as yes or no choices |
| `wallpaper` | The new picture as `image` |

The calls that show a dialog return once the user answered. `response` is that
of the portal specification: 0 allowed, 1 refused or dismissed, 2 ended
otherwise.

The interface is private to Fluo: the backend and the shell are always
installed together. Later dialogs, such as the file chooser, are further
methods of it.

**Who may call it:** only Fluo's backend. On every call, `Close` included, the
shell checks that the caller:

1. owns `org.freedesktop.impl.portal.desktop.fluo`, and
2. runs the backend's installed binary. The name alone proves nothing, as any
   program can claim it while the backend is not running, or take it over with
   `ReplaceExisting`.

The path of the binary is built into the shell: `cargo xtask`
passes `FLUO_PORTAL_PATH` to Cargo. The same variable in the shell's environment
overrides it. A shell built without it refuses every call. The files are
compared, not their names, so after reinstalling, restart the backend.

The shell's own name cannot be taken from it while it runs. Sandboxed
applications reach neither the backend nor this service, as Flatpak filters the
session bus.

**What this does not stop:** D-Bus cannot prove what a program of the same user
is doing.

- Such a program can start the real backend with code of its own loaded into
  it, or send a call and then replace itself with the backend's binary.
- It can own `io.liri.Fluo.Dialogs` when no shell runs, and answer the backend.
  The backend does not check who it asks.

**IDs:** the backend chooses one for each request, and never uses it again. Two
calls are handled concurrently, so a `Close` or an `UpdateChoices` may arrive
before the request it is about. The shell remembers it until the request comes.

### When a request ends early

| What happens | What follows |
| --- | --- |
| No shell runs | The call fails with `ServiceUnknown` |
| The shell exits, restarts or reloads while the dialog is up | The bus fails the call with `NoReply`. The new shell does not show the dialog again |
| xdg-desktop-portal closes the request, or leaves the bus | The backend calls `Close`, and the dialog is taken down |
| The backend leaves the bus, or is replaced | The shell takes its dialogs down |

In each case that leaves xdg-desktop-portal to answer, the response is 2, so
access is refused. The backend never retries, as the application can ask again.

**A shell that reloads** starts its new service before the old one is gone, so
it asks for the name without replacing the owner, and gets it when the old one
goes away.

### In the shell

- **`crates/dialogs`** (`fluo-dialogs`) is plain Rust and tested. It has the
  backend's proxy and the shell's service, which connects from a thread of its
  own and hands the requests over one at a time, of either kind, in the order
  they came.
- **`imports/dialogs`** is the QML module `Fluo.Dialogs`, with the singleton
  `Dialogs`: `accessRequested(ticket, …)`, `appChooserRequested(ticket, …)`,
  `launcherRequested(ticket, …)`, `choicesChanged(ticket, choices)` and
  `requestClosed(ticket)` are emitted on Qt's thread, and
  `grant(ticket, selected)`, `choose(ticket, value)` and `deny(ticket)` answer.
- **`shell/Modules/Portal/`** has `AccessDialog.qml`, `AppChooserDialog.qml`
  and `InstallDialog.qml`, on top of `PortalDialog.qml`.

### The dialogs

They show their texts as plain text, as these come from applications, and cut
off long ones. They come up by themselves, unlike the other dialogs of the
shell, which the user asks for:

- **Escape refuses.** A press outside does nothing.
- **Nothing but refusing works for half a second**, so that a click or a key
  press meant for what was there before does no harm.
- **They give way** to the power dialogs, and come back after them, so that the
  power button always shows something. While another dialog is open, they wait.
- **They go on [the screen the user is at](outputs.md#the-active-output)**, and
  the other screens are dimmed.

## Not implemented

These are not exported, so xdg-desktop-portal takes them from the next
backend in `fluo-portals.conf`.

| Interfaces | Why |
| --- | --- |
| FileChooser, Print | The GTK backend has their dialogs, and Fluo's shell has none |
| Screenshot, ScreenCast, RemoteDesktop, InputCapture, Clipboard, GlobalShortcuts | fluo-compositor has no capture or input protocols for them yet |

## Development

Inside a nested session, from a Fluo terminal, run a backend from the source
tree in place of the installed one:

```sh
cargo run -p xdg-desktop-portal-fluo -- --replace
```

The shell refuses the dialogs of a backend that is not the installed one. To
use them, start the compositor, and with it the shell, with the path of yours:

```sh
FLUO_PORTAL_PATH="$PWD/target/debug/xdg-desktop-portal-fluo" cargo run -p fluo-compositor
```

The backend [only takes calls](#who-may-call-it) from xdg-desktop-portal. To
call it with `gdbus`, start one that takes them from `gdbus` instead:

```sh
FLUO_XDG_DESKTOP_PORTAL_PATH=/usr/bin/gdbus cargo run -p xdg-desktop-portal-fluo -- --replace
```

`cargo test -p xdg-desktop-portal-fluo` runs it on a private bus against
mocks of:

- the notification server
- the launcher
- logind
- AccountsService
- an application

The dialogs are asked of the real service of `fluo-dialogs`, in the test's
process.

The dialog service has tests of its own:

- `cargo test -p fluo-dialogs`: the queue, the proxy against the service over a
  peer-to-peer connection, and who may call it on a private bus.
- `tests/dialogs.rs`: a question reaches QML, and the answer gets back.

The tests on a private bus are skipped without `dbus-daemon`. What is not
tested without a session is the dialogs themselves.

## Current limits

- **Dialogs:** the interfaces that show one need the shell to run.
- **The dialogs** go on one screen only, and not on the lock screen: they
  wait under it.
- **`AppChooser`** returns no activation token, so the chosen application may
  not come to the front.
- **Email** ignores `activation_token`, because the launcher takes none.
