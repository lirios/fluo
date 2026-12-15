// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

pragma ComponentBehavior: Bound

import QtQuick
import Fluid as MD

// A setting that is on or off
MD.ListItem {
    id: row

    signal switched(bool value)

    width: parent?.width ?? 0
    segmented: true
    onClicked: row.switched(!row.checked)

    trailing: MD.Switch {
        id: toggle

        checked: row.checked
        Accessible.name: row.text
        onToggled: {
            row.switched(toggle.checked);
            // Shows the setting, even if it was not stored
            toggle.checked = Qt.binding(() => row.checked);
        }
    }
}
