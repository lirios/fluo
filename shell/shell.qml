// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//@ pragma ShellId fluo.shell

import Quickshell

import qs.Modules.Background
import qs.Modules.Lock
import qs.Modules.Notifications
import qs.Modules.Shelf

ShellRoot {
    PopupCatcher {
        id: popupCatcher

        Background {}

        Shelf {
            popupCatcher: popupCatcher
        }

        Notifications {}
    }

    Lock {}
}
