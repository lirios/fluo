<!--
SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
SPDX-License-Identifier: CC0-1.0
-->

# Audio

`Fluo.Services.Audio` (`imports/audio/`) gives the
[Sound settings](settings.md) the output and input devices, the streams of
applications and the sound cards. It is a client of PulseAudio, or of
pipewire-pulse, which speaks the same protocol. It replaces the settings module
of [lirios/pulseaudio](https://github.com/lirios/pulseaudio).

The shell does not use it: it follows PipeWire through
`Quickshell.Services.Pipewire`, which only loads inside Quickshell. Volumes are
on the same scale in both, so 50% is the same everywhere.

## What it exposes

`Audio` is a singleton.

| Member | Meaning |
| --- | --- |
| `available` | Whether a sound server is answering. |
| `outputs`, `inputs` | The devices. |
| `playback`, `recording` | What applications play and record. |
| `cards` | The sound cards. |
| `setDefaultOutput(name)`, `setDefaultInput(name)` | Make a device the default one. |
| `setVolume(kind, key, volume)`, `setMuted(kind, key, muted)` | For a device or a stream; `kind` is `Audio.Output`, `Input`, `Playback` or `Recording`. |
| `setCardProfile(key, profile)` | What a card is used as. |

Setters do not wait: the lists change once the server confirms. Volumes are 0
at silence, 1 at 100% and at most 1.5.

## The lists

Each list is an `AudioList`, a list model with a `count` property and a role for
each value of a row:

| Roles | Rows |
| --- | --- |
| `key`, `name`, `description` | All |
| `volume`, `muted` | Devices and streams |
| `isDefault` | Devices |
| `iconName`, `hasVolume` | Streams |
| `profiles`, `activeProfile` | Cards |

`key` is the index of the server. The `name` of a device is what the server
calls it and `description` is what to show; for a stream they are the name of
the application, which may be empty, and the title of what it plays.

A change updates the roles that differ in the row, and only rows that come and
go are inserted and removed. A view keeps its delegates, so a slider is not
destroyed while it is dragged. This is why the lists are models with plain
roles, rather than a `QVariantList` that is replaced as a whole, as the
batteries of [Computer](computer.md) are.

## What is listed

- **Devices:** all outputs, and all inputs but the monitors of the outputs.
- **Streams:** those that applications opened. Left out are the streams of the
  server's own modules, such as loopbacks, filters and combined outputs (no
  client, `node.virtual` or `node.link-group`), event sounds (`media.role` of
  `event`) and level meters (peak detection, `stream.monitor`, or a known volume
  control).
- **Cards:** every card, with the profiles that are available and the active one,
  the preferred first.

The name and the icon of an application come from its desktop entry, found by
the portal's application id, `application.id`, the icon name, the binary or the
application name, and else from what the stream says.

## Where the logic lives

The module is only glue around `fluo-audio` (`crates/audio/`):

- `Service` (`service.rs`) follows the server from a thread of its own, and
  hands each list that changed to a callback. libpulse runs a threaded mainloop,
  whose callbacks only send what they got to that thread.
- `state.rs` decides what is listed, `apps.rs` names applications, and
  `rows.rs` has the roles and the steps from one list to the next.

No sound server is not an error: `available` is `false`, the lists are empty,
and the service tries again every two seconds, also after a server went away.
It never starts a server.

Volumes are set on the loudest channel and the others follow, so the balance is
kept.

## Testing

`crates/audio/tests/` and `tests/audio.rs` run a private server: `pipewire`,
`wireplumber` without its hardware monitors, and `pipewire-pulse`, in their own
directories and on their own bus, with `pactl`, `pacat` and `parec` as other
clients. They skip when those are not installed. The server has no sound cards,
so switching profiles has no test against a server.

To try the settings on such a server, set `PULSE_SERVER` to its socket.

## Limits

- No volume of event sounds, ports, balance, moving a stream to another device
  or level meters.
- Changing the volume of a silent device or stream sets every channel to the
  same value.
