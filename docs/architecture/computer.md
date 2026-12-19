<!--
SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
SPDX-License-Identifier: CC0-1.0
-->

# Computer

`Fluo.Services.Computer` (`imports/computer/`) tells the shell and the
settings application what the device can do, such as suspend or power off, the
state of its power supply and batteries, and its power profiles. It replaces the C++ module of the same name, and is the second QML
import written in Rust. [Brightness](brightness.md) explains how such a module
is built.

```qml
import Fluo.Services.Computer

Button {
    visible: Computer.canSuspend
    onClicked: Computer.suspend()
}
```

## What it exposes

`Computer` is a singleton. A daemon that is missing is not an error: its
capabilities are `false`.

| Member | Meaning |
| --- | --- |
| `login1Available`, `upowerAvailable` | Whether systemd-logind and UPower answered. |
| `canPowerOff`, `canReboot`, `canSuspend`, `canHibernate`, `canHybridSleep` | Whether logind allows the action, possibly after the user authenticates. |
| `powerSource` | `Computer.ACPower` or `Computer.BatteryPower`. |
| `lidPresent`, `lidClosed` | The lid, from UPower. |
| `batteries` | The devices with a battery: the computer's own, UPSes and peripherals. See [batteries](#batteries). |
| `powerProfilesAvailable` | Whether a power profiles service answered. |
| `powerProfiles`, `powerProfile` | The [profiles](#power-profiles), and the active one. Writing `powerProfile` asks for another. |
| `performanceDegraded` | Why performance is lower than it should be, such as `lap-detected`, or empty. |
| `powerOff()`, `reboot()`, `suspend()`, `hibernate()`, `hybridSleep()` | Do the action. |
| `refresh()` | Ask the daemons again, such as after the system policy changed. |
| `requestFailed(action, errorName, errorMessage)` | An action was refused or failed. `action` is the name of the method, such as `Suspend`, or `SetPowerProfile`. |

An action lets polkit ask the user to authenticate, and the call does not wait
for that: the shell keeps running, and `requestFailed` reports a refusal later.

## Batteries

Each entry of `batteries` is an object:

| Property | Meaning |
| --- | --- |
| `name` | The model, or else the vendor; may be empty. |
| `kind` | UPower's type, such as `battery`, `ups`, `mouse` or `gaming-input`. |
| `percentage` | The charge from 0 to 100, or -1 when the device only tells roughly. |
| `level` | Then `low`, `critical`, `normal`, `high` or `full`; else empty. |
| `state` | `charging`, `discharging`, `full`, `empty`, `not-charging` or empty. |

The computer's batteries are listed one by one, not as UPower's
`DisplayDevice`. The session [warns](session.md#battery-warnings) when they run
low.

## Power profiles

The profiles come from `org.freedesktop.UPower.PowerProfiles`, which
`power-profiles-daemon` and `tuned-ppd` provide, and which remembers the
choice. Without it, `powerProfilesAvailable` is `false`, and the shell and the
settings show nothing about profiles. `powerProfile` changes once the service
says it did.

## Where the logic lives

The module is only glue, and it has no D-Bus code of its own:

- `fluo-logind` (`crates/logind/`) is where everything that talks to logind
  lives, so the module and the compositor, which will handle the power keys,
  share it. `fluo_logind::power` has the actions, the answers of `Can*`
  (`yes`, `challenge`, `no`, `na`: an answer it does not know is a no) and
  `perform`, which sets the flag that lets polkit prompt.
- `fluo-power` (`crates/power/`) follows the daemons. `Service` runs a thread
  of its own, with zbus, and reports what changed to a callback, so a slow or
  missing daemon never stalls the user interface. It asks again when a daemon
  appears on the bus, forgets it when it leaves, and follows property changes,
  and devices that come and go. `watch_devices` and `watch_profiles` are the
  streams it uses for those, and the session uses the former on its own
  runtime. The tests run against mock daemons on a private bus, including one
  that goes away and comes back.
- The QML module turns each event into properties on the Qt thread, with
  cxx-qt's `qt_thread()`, and emits the signal of each one that differs.

`tests/computer.rs` tests the registration and the properties
from QML, against a fake daemon on the private bus that stands in for the
system bus.
