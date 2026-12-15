// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import Fluid as MD
import Fluo.Services.AccountsService

// An account in the list
MD.ListItem {
    id: row

    required property UserAccount user
    readonly property string role: user?.accountType === UserAccount.Administrator ? qsTr("Administrator") : qsTr("Standard")

    width: parent?.width ?? 0
    segmented: true
    text: user?.displayName ?? ""
    supportingText: user ? qsTr("%1 · %2").arg(user.userName).arg(row.role) : ""
    leading: UserAvatar {
        source: row.user?.iconSource ?? ""
    }
    trailing: MD.Symbol {
        name: MD.Symbols.chevronRight
    }
}
