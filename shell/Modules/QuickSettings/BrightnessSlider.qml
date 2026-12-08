// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import QtQuick.Layouts
import Fluid as MD
import Fluo.Services.Brightness

RowLayout {
    visible: Brightness.available

    MD.Symbol {
        Layout.preferredWidth: 40
        name: MD.Symbols.brightnessMedium
        color: MD.Style.onSurfaceVariantColor
    }

    MD.Slider {
        Layout.fillWidth: true
        value: Brightness.value
        Accessible.name: qsTr("Brightness")
        valueIndicatorText: Math.round(value * 100) + "%"
        onMoved: Brightness.value = value
    }
}
