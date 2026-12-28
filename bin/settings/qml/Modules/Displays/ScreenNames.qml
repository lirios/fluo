// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

pragma Singleton

import QtQuick
import Fluid as MD

// How screens are called
QtObject {
    // The name of a connector is always there, and tells two monitors of the
    // same model apart
    function title(connector: string, modelName: string, builtIn: bool): string {
        if (builtIn)
            return qsTr("Built-in display");
        return qsTr("%1 (%2)").arg(modelName || qsTr("Display")).arg(connector);
    }

    function symbol(builtIn: bool): string {
        return builtIn ? MD.Symbols.laptop : MD.Symbols.monitor;
    }

    function resolution(size: var): string {
        return qsTr("%1 × %2").arg(size.width).arg(size.height);
    }
}
