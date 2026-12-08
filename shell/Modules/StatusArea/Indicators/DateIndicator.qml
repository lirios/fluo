// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import Fluid as MD

MD.Label {
    required property date date

    typescale: MD.Tokens.typescale.labelLarge
    text: date.toLocaleDateString(Qt.locale(), "d MMM")
    verticalAlignment: Text.AlignVCenter
    Accessible.ignored: true
}
