<!--
SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
SPDX-License-Identifier: CC0-1.0
-->

# Accounts

`Fluo.Services.AccountsService` (`imports/accounts/`) is the shell's
frontend to [AccountsService](https://gitlab.freedesktop.org/accountsservice/accountsservice),
the `org.freedesktop.Accounts` service that lists the user accounts of the
system and changes them. It replaces the C++ module of the same name, and is
the fourth QML import written in Rust, built like [Brightness](brightness.md).

```qml
import QtQuick
import Fluo.Services.AccountsService

Column {
    Text {
        text: Accounts.currentUser?.displayName ?? ""
    }

    Repeater {
        model: Accounts.users

        Text {
            required property UserAccount user

            text: user.userName
        }
    }
}
```

## What it exposes

- **`Accounts`**, a singleton: whether the daemon answers (`available`), its
  version, `hasNoUsers` and `hasMultipleUsers`, the `currentUser` that runs the
  shell, the `users` model, and `usersLanguages`, read on demand with
  `loadUsersLanguages()`. It finds users (`findUserById()`, `findUserByName()`,
  and `userFound`), creates and deletes them, and adds accounts to the model or
  removes them (`cacheUser()`, `uncacheUser()`).
- **`UserAccount`**, which the shell does not create: its properties, from
  `userName` to `loginTime`, are read-only. The setters, such as
  `setRealName()`, ask the daemon, and the properties change when the daemon
  confirms it. `AccountType` and `PasswordMode` are enums of the class.
- **`UsersModel`**, with the `user` role and `count`.

Everything is asynchronous. A refusal or a failure is `requestFailed(method,
errorName, errorMessage)`, on `Accounts` or on the `UserAccount` that was asked.
A password changes no property, so `passwordSet()` says that the daemon took it.
Changes that need authorization let polkit ask the user to authenticate, which
needs a polkit agent in the session, and the shell keeps running meanwhile.
A missing daemon is not an error: `available` is `false`.

`loginHistory` is an array of `{loginTime, logoutTime, type}` and
`expirationPolicy` an object of `{valid, accountExpiration, lastPasswordChange,
minDaysBetweenChanges, ...}`. They were value types of the C++ module, and
they are read the same way from QML. A time that is not set is an invalid
date.
Expiration settings and the languages used on the system are read on demand,
with `UserAccount.loadExpirationPolicy()` and `Accounts.loadUsersLanguages()`.

## Where the logic lives

The module only turns events into properties, and has no D-Bus code:

- `fluo-accounts` (`crates/accounts/`) follows the daemon from a thread of its
  own, with zbus. It reads the properties of each user, follows their `Changed`
  signals, the manager's `UserAdded` and `UserDeleted`, and the daemon
  appearing or leaving, and reports what changed as events. Its calls let
  polkit prompt, and run apart from the rest, so a prompt never holds
  anything up. Its tests run against a mock AccountsService on a private bus.
- `hash_password()` hashes a password with the strongest method of libxcrypt
  and a random salt, as `crypt(3)` does, so the daemon never receives it in
  clear. The clear text is wiped after use. The plugin links to libcrypt.
- The module owns the `UserAccount` objects as children of `Accounts`: it
  creates one for each user the service reports, lists it in the model once
  the service says it is one of the cached accounts, and deletes it when the
  account is gone, unless it is the current user.

`tests/accounts.rs` tests what QML sees of the module, against a
mock AccountsService.
