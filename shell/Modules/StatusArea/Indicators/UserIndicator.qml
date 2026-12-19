// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import Quickshell
import Fluo.Services.AccountsService

import qs.Modules.Login
import qs.Theme

// Picture of the user who runs the shell, or their initial
ProfilePicture {
    readonly property string displayName: Accounts.currentUser?.displayName || (Quickshell.env("USER") ?? "")

    objectName: "userIndicator"
    implicitWidth: Theme.statusAreaIconSize
    implicitHeight: Theme.statusAreaIconSize
    name: displayName
    source: Accounts.currentUser?.iconSource ?? ""
    Accessible.ignored: true
}
