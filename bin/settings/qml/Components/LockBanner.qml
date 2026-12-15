// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import Fluid as MD
import Fluo.Services.Polkit

// Says that the settings of a module are locked, and unlocks them. Nothing shows
// when they are not, or when the module has nothing to unlock.
Column {
    id: banner

    property AuthorizedAction authorization

    visible: authorization !== null && !authorization.authorized
    spacing: 8

    MD.Label {
        x: 16
        width: banner.width - 32
        text: qsTr("Some settings are locked. Unlock them to change them.")
        typescale: MD.Tokens.typescale.bodyMedium
        color: MD.Style.onSurfaceVariantColor
        wrapMode: Text.WordWrap
    }

    MD.Label {
        x: 16
        width: banner.width - 32
        visible: text !== ""
        text: banner.authorization?.errorMessage ?? ""
        textFormat: Text.PlainText
        color: MD.Style.errorColor
        wrapMode: Text.WordWrap
    }

    MD.Button {
        x: 16
        type: MD.Button.Type.Tonal
        text: banner.authorization?.busy ? qsTr("Waiting for you to log in…") : qsTr("Unlock")
        enabled: !banner.authorization?.busy
        onClicked: banner.authorization.authorize()
    }
}
