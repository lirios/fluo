// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//@ pragma ShellId fluo.greeter

// The login screen that greetd runs, as the greeter user, with
// `fluo-compositor --greeter`: see docs/architecture/greeter.md. It shares
// the theme, the background and the login card with the shell, and nothing
// that needs a session: there is no Fluo.Session, no user settings and no
// polkit agent here.

import Quickshell

import qs.Modules.Greeter
import qs.Modules.Power

ShellRoot {
    Greeter {}

    PowerConfirmationDialog {}
}
