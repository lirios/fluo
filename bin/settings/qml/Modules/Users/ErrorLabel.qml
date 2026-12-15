// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import Fluid as MD

// Why the last request failed, shown when there is a reason
MD.Label {
    width: parent?.width ?? 0
    visible: text !== ""
    textFormat: Text.PlainText
    color: MD.Style.errorColor
    wrapMode: Text.WordWrap
}
