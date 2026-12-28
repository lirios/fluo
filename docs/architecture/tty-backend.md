<!--
SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
SPDX-License-Identifier: CC0-1.0
-->

# The tty backend

The tty backend (`bin/compositor/src/backend/tty.rs`) runs `fluo-compositor`
on a console: from a display manager, or after a console login. It drives the
screens with DRM/KMS, renders with GLES on GBM, and reads input with libinput.
The other backend, winit, shows Fluo in windows of another desktop.

It is called tty because of where it runs, as in niri. Anvil calls it udev,
and cosmic-comp calls it kms, but udev, KMS and libinput are only parts of it.

## Choosing a backend

In order:

1. `--backend=tty` or `--backend tty` (`winit` or `tty`). The last one wins.
2. `FLUO_COMPOSITOR_BACKEND=winit|tty`, when not empty.
3. winit when `WAYLAND_DISPLAY` or `DISPLAY` is set and not empty, else tty.
   This is the rule `fluo-session` uses to know it is nested.

An unknown backend or argument is an error. fluo-session passes what follows
`--` to the compositor, so `fluo-session -- --backend=tty` works.

On a real login, fluo-session starts the compositor without a display, so the
tty backend is chosen. Nested, it inherits the host's `WAYLAND_DISPLAY`.

## Login session

Fluo controls its login session through logind, without libseat, so it only
works with systemd-logind. `fluo_logind::controller::Controller`
(`crates/logind/`) does the D-Bus part with the blocking API. The compositor's
`backend/tty/session.rs` only gives it to smithay as a `Session`, for libinput.

**Taking control:**

1. The session is the one named by `XDG_SESSION_ID`, or else the one of the
   process (`GetSessionByPID`). fluo-session sets `XDG_SESSION_ID` for the
   compositor, even when it had to look for it by process.
2. It must be on a seat with consoles (`Seat.CanTTY`). Otherwise Fluo says to
   start from a console login or a display manager, and exits.
3. `TakeControl(false)`. It fails if another process controls the session.
4. `SetType("wayland")`, so that a session started from a console login stops
   being a `tty` session. A failure is only reported.

**Who may hold the GPU.** The GPU has one DRM master at a time, and
`TakeDevice` fails with `EBUSY` while another program is it. logind takes the
master from the session that goes to the background, but not from a program
that is not part of a session it controls. A console that draws with the GPU,
such as `kmscon`, keeps it on its own console, so Fluo cannot start there:
Fluo says that another program holds the GPU. Start it on a console that does
not, such as a getty (`systemctl start getty@tty4`), run `kmscon` with
`--no-drm`, or start Fluo from a display manager.

Fluo must also be in the foreground when it starts. In the background, logind
gives it a device without the master, and Fluo asks for the console first.

**Devices.** `TakeDevice(major, minor)` opens a device, from its device file's
numbers, and `ReleaseDevice` gives it back. The descriptors are close-on-exec,
so Quickshell and applications don't inherit them. The GPU and every input
device libinput opens come this way.

**While another session is in front.** logind sends signals, which arrive on two
threads of `fluo-logind` and reach the event loop through a channel:

| Signal | What Fluo does |
| --- | --- |
| `PauseDevice` of the GPU | Pauses DRM, drops the frame in flight and releases the held keys |
| `PauseDevice` of type `pause` | Also answers `PauseDeviceComplete`, which logind waits for |
| `Active(false)` (`PropertiesChanged`) | Suspends libinput, and pauses DRM if it is not yet |
| `ResumeDevice` of the GPU | Activates DRM, resets its buffers and looks at the screens again |
| `Active(true)` | Resumes libinput, and does the same if DRM is still paused |
| `PrepareForSleep(true)` | Restores a dimmed backlight. The shell locks the screen before sleep, and Fluo holds no sleep inhibitor |
| `PrepareForSleep(false)` | Resets the screen's state and buffers, and looks at the screens again |

The descriptor that `ResumeDevice` carries shares its file with the one Fluo
has, so Fluo ignores it.

**Consoles.** Ctrl+Alt+F1 to F12 produce the keysyms `XF86Switch_VT_1` to
`XF86Switch_VT_12`. They become a `BackendRequest::SwitchVt` that the backend
does with `Seat.SwitchTo`. Like the brightness keys, they are caught before the
lock screen and exclusive layer surfaces get every key, so they work while the
screen is locked, and their release never reaches a client. Nested, the
requests are dropped, because the host desktop has these keys.

## Devices

- **GPU.** The seat's primary GPU (`udev::primary_gpu`), or else the first one.
  Fluo drives one GPU, and says so about the others. udev events for the GPU
  itself matter: `Changed` means a screen was plugged in or out, and `Removed`
  stops the compositor.
- **Rendering.** `GlesRenderer` on an EGL display made from the GBM device.
  `DrmOutputManager` allocates scan-out buffers with GBM, in `XRGB8888` or
  `ARGB8888`, and uses the cursor plane and direct scan-out when it can.
- **linux-dmabuf.** Announced with feedback for the GPU's render node, so that
  Mesa clients know which GPU to use. There is no `wl_drm`, because that needs
  smithay's `use_system_lib`.
- **Input.** libinput, assigned to the seat, with devices opened through the
  session, and set up as [their settings](compositor.md#mice-and-touchpads)
  say. Mice and touchpads send relative motion, which moves the pointer and
  stops at the edges of the desktop.

## Screens

Fluo drives every connector that is connected and has a mode and a CRTC: the
built-in panel (eDP, LVDS or DSI) first, and then the others in their order.
Connectors marked `non-desktop`, such as headsets, are left alone. After every
change it looks again, stops driving the screens that are gone, and starts with
the new ones. [Screens](outputs.md) has where they go on the desktop, how
monitors are identified, and what happens to windows.

Each screen starts in its preferred mode, or else the largest and fastest one,
at scale 1. [Other programs](outputs.md#setting-screens-up) can change that, and
turn screens off. If none would be left on, such as after unplugging the only
one that was, the first is turned on.

**CRTCs.** Each screen needs one of its own, from those that can drive its
connector. Screens keep theirs when others come, unless a new one cannot do
with another. When there are not enough, the first screens get them. A screen
that cannot be driven is reported and counts as off, and is tried again when
something changes.

**The lid.** With the lid closed, the built-in panel is not driven when another
screen is usable: that is docking, and the windows move to the other screens as
for an unplugged one. Opening the lid turns the panel on again.

**One of the screens** is special for some things: the built-in panel when it is
on, or else the first screen. Touchscreens are taken for a part of it, and turn
with it, and the brightness keys are for its [backlight](#backlight).

## Blanking

When the user [stays away](compositor.md#idling), Fluo disables the planes,
connector and CRTC of every screen (`DrmCompositor::clear`), and draws nothing until
input comes back, when the next frame sets the mode again. A lock asked for
meanwhile is confirmed, because nothing of the session can be seen.

## Power keys and the lid switch

On a console, the compositor holds logind's `handle-power-key`,
`handle-suspend-key` and `handle-hibernate-key` inhibitors (`Fluo/Keys`) and
`handle-lid-switch` (`Fluo/Lid`), in block mode, for as long as it lives
(`bin/compositor/src/logind.rs`). Nested, it takes none, because the host
desktop needs them. If it cannot take both, or cannot read
[the power settings](compositor.md#settings), it says so and takes neither, and
logind goes on handling the keys and the lid.

**Keys.** They are matched by key code, as logind does, so they do not depend
on the layout, and are caught before the lock screen and exclusive layer
surfaces get every key:

| Key codes | Key | What it does |
| --- | --- | --- |
| `KEY_POWER`, `KEY_POWER2` | Power | What the power button setting says |
| `KEY_SLEEP` | Suspend | Suspends |
| `KEY_SUSPEND` | Hibernate | Hibernates |

A press of a key already held is ignored, and the release never reaches a
client. The press asks the backend, which acts on it, except for the power
button when holding it down does something else: the backend then waits for the
release, or a timer of 5 seconds, whichever comes first, using the release
that the compositor also passes on. The backend asks logind from a thread of
its own, so that D-Bus never blocks rendering or input, without letting polkit
prompt.

**Lid.** libinput reports the lid as a switch, and also when it is already
closed at startup, right after it adds the device: that one only turns the
panel off if another screen is usable. Closing the lid then:

- with another usable screen (docked), turns the panel off, and moves the
  windows there;
- otherwise does what [the settings](compositor.md#power-keys-and-the-lid-switch)
  say, which is to suspend by default.

Opening the lid turns the panel on again. Unplugging the other screen behind a
closed lid does the same as closing it. While another session has the GPU, the
lid is only remembered, and applied when Fluo gets the GPU back.

## Frames

Each screen has frames of its own. It is `Idle`, `Queued` (waiting for the next vblank), or `QueuedAndDirty`
(something changed since).

- A redraw request renders right away when `Idle`. Otherwise it marks the
  frame dirty.
- A frame is the cursor, then the elements of the output, as with winit. If
  it shows nothing new, it is not queued.
- After queuing a frame, frame callbacks are sent. After an empty one, they are
  sent one refresh later by a timer, so that clients drawing the same thing
  again don't keep the CPU busy.
- At the vblank, the frame is submitted. Fluo renders again if it was dirty or
  a window animation is running, and goes `Idle` otherwise.
- While paused, nothing is rendered. A lock is confirmed once every screen
  has shown a frame, or without a screen, because nothing is visible.

**Cursors.** Named cursors are drawn by Fluo, because no host does it. The
theme comes from `XCURSOR_THEME` (`default`) and `XCURSOR_SIZE` (24). A
cursor the theme lacks falls back to the default one, and then to a plain
arrow. Animated cursors show only their first frame. Cursor surfaces from
clients are drawn with the rest of the output.

## Backlight

The brightness keys (`XF86MonBrightnessUp` and `Down`) step the backlight by 5%
of its range, and never to 0, which turns some panels off. `fluo-backlight`
(`crates/backlight/`) picks the device of the [main screen's](#screens) connector, or else the
first by kind (firmware, platform, raw), reads its current value again, and
writes the new one through logind's `SetBrightness`, with `fluo-logind`. That
needs no root and no udev rule. Without a backlight, the keys do nothing. The
shell shows the new value on the [on-screen display](osd.md).

**Dimming** a user who is [away](compositor.md#idling) is in
`bin/compositor/src/backlight.rs` too. A screen that is darker than the target
already is left alone, as is a screen without a backlight. The brightness from
before comes back:

- with input, or an inhibitor that appears before the screen blanks
- before sleep. Fluo holds no sleep inhibitor, so this relies on the time that
  the shell takes to lock; if sleep comes first, waking restores it
- when leaving the console. If logind refuses that of a session no longer in
  front, coming back restores it
- when the compositor ends. The session ends it with `SIGTERM`, so it handles
  that, `SIGINT` and `SIGHUP`: it restores the brightness, then ends as the
  signal would have ended it. A crash or `SIGKILL` leaves the screen dim

A brightness that someone else changed in the meantime is kept. logind does not
answer `SetBrightness`, so a brightness key right after restoring steps from
the restored value, whether or not sysfs shows it yet.

## Current limits

- **One GPU.** The screens of the others stay off.
- **logind only.** There is no seatd.
- **`logind.conf` is not followed** for the keys and the lid: the
  [power settings](compositor.md#power-keys-and-the-lid-switch) say what they do.
- **The lid is not followed while another session is in front**, because
  libinput is suspended then.
- **Touchscreens** are always taken for a part of the main screen, whichever
  one they are on.
- **The limits of [screens](outputs.md#current-limits).**
- **No GPU hotplug**, such as a dock with a GPU.
- **Not run on hardware yet.** The pieces are tested without a GPU: backend
  selection, choosing the screens, modes and CRTCs, decoding logind's signals, the
  controller against a mock logind, the keys, and pointer motion.
