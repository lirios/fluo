// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import QtQuick.Layouts
import Fluid as MD

// Lays out the pieces of the quick settings, each of which shows itself only
// when it has something to control
ColumnLayout {
    id: root

    signal pageRequested(string name)
    signal closeRequested

    spacing: MD.Tokens.measurement.space150

    GridLayout {
        Layout.fillWidth: true
        columns: 2
        columnSpacing: MD.Tokens.measurement.space100
        rowSpacing: MD.Tokens.measurement.space100
        uniformCellWidths: true

        WifiTile {
            onDetailsRequested: root.pageRequested("network")
        }

        BluetoothTile {
            onDetailsRequested: root.pageRequested("bluetooth")
        }

        DoNotDisturbTile {}

        MicrophoneTile {}

        PowerProfileTile {
            onDetailsRequested: root.pageRequested("power-profile")
        }
    }

    MediaControls {
        Layout.fillWidth: true
    }

    VolumeSlider {
        Layout.fillWidth: true
        hasDetails: true
        onDetailsRequested: root.pageRequested("audio")
    }

    BrightnessSlider {
        Layout.fillWidth: true
    }

    // Footer
    RowLayout {
        Layout.fillWidth: true

        BatteryStatus {}

        Item {
            Layout.fillWidth: true
        }

        SettingsButton {
            onCloseRequested: root.closeRequested()
        }

        LockButton {
            onCloseRequested: root.closeRequested()
        }

        PowerButton {
            onClicked: root.pageRequested("power")
        }
    }
}
