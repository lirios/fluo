// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//@ pragma ShellId fluo.shell

import Quickshell

import qs.Modules.Background
import qs.Modules.Lock
import qs.Modules.Notifications
import qs.Modules.Osd
import qs.Modules.Polkit
import qs.Modules.Portal
import qs.Modules.Power
import qs.Modules.ScreenLabels
import qs.Modules.Shelf
import qs.Modules.Shortcuts

ShellRoot {
    PopupCatcher {
        Background {}

        Shelf {}

        Notifications {}
    }

    PowerConfirmationDialog {}

    PowerMenuDialog {}

    SessionBlockers {}

    AccessDialog {}

    AppChooserDialog {}

    InstallDialog {}

    AuthenticationDialog {}

    Lock {}

    Shortcuts {}

    Osd {}

    ScreenLabels {}
}
