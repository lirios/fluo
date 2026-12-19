// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

pragma ComponentBehavior: Bound

import QtQuick
import Fluid as MD
import io.liri.Fluo.Settings

// An output or an input, which can be made the default one
VolumeRow {
    id: row

    required property string name
    required property string description
    required property bool isDefault

    signal chosen(string name)

    text: description
    picture: MD.RadioButton {
        checked: row.isDefault
        Accessible.name: qsTr("Use %1").arg(row.text)
        onClicked: {
            row.chosen(row.name);
            // Shows the default of the server, even if it did not change
            checked = Qt.binding(() => row.isDefault);
        }
    }
}
