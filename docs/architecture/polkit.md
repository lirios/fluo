<!--
SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
SPDX-License-Identifier: CC0-1.0
-->

# Polkit

`Fluo.Services.Polkit` (`imports/polkit/`) tells QML whether the program may do
something that [polkit](https://gitlab.freedesktop.org/polkit/polkit) guards,
and asks the user to authenticate for it. [Settings](settings.md) uses it to
lock the pages that manage the user accounts until the user unlocks them, as
the old Liri settings did. It is built like [Brightness](brightness.md).

```qml
import Fluo.Services.Polkit

AuthorizedAction {
    id: authorization

    actionId: "org.freedesktop.accounts.user-administration"
}

Button {
    enabled: !authorization.authorized
    text: qsTr("Unlock")
    onClicked: authorization.authorize()
}
```

## What it exposes

`AuthorizedAction` is the lock of one polkit action.

| Member | Meaning |
| --- | --- |
| `actionId` | The action to follow, which can be set again. |
| `authorized` | Whether the program is authorized for it. |
| `busy` | Whether the user is being asked to authenticate. |
| `errorMessage` | Why the last `authorize()` did not work: empty if it did, or if the user closed the prompt. |
| `authorize()` | Asks the user to authenticate, unless `authorized` already. |

The state is read when `actionId` is set, without asking anything, so an action
that polkit allows to everyone, or that was authorized a moment ago, starts
unlocked. It follows polkit from there: the lock closes again when a temporary
authorization runs out or is revoked.

Authenticating needs a polkit agent in the session. Fluo does not run one yet,
so without another one `authorize()` fails with a message that says so, which
`errorMessage` carries.

## Where the logic lives

The module only turns events into properties. `fluo-polkit` (`crates/polkit/`)
follows polkit from a thread of its own, with zbus and the `zbus_polkit`
crate's proxy of `org.freedesktop.PolicyKit1.Authority`, because
authenticating waits for the user, and reports what changed as events. The
program is named to polkit by its process, as libpolkit does, so that what the
user authorizes also holds for the calls that a service such as AccountsService
checks on its behalf. Its tests run against a mock polkit on a private bus, and
`tests/polkit.rs` tests what QML sees of the module.

Unlocking is for the interface. A service that guards a call still asks
polkit by itself, and Fluo's calls to it let polkit prompt, so a page that is
not locked still works.
