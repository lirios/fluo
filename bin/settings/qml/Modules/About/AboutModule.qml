// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import QtCore
import io.liri.Fluo.Settings

ModulePage {
    title: qsTr("About")

    SettingsGroup {
        width: parent.width
        title: qsTr("Device")

        InfoRow {
            text: qsTr("Device name")
            supportingText: SystemInformation.machineHostName
        }

        InfoRow {
            text: qsTr("Processor architecture")
            supportingText: SystemInformation.currentCpuArchitecture
        }
    }

    SettingsGroup {
        width: parent.width
        title: qsTr("Software")

        InfoRow {
            text: qsTr("Operating system")
            supportingText: SystemInformation.prettyProductName
        }

        InfoRow {
            text: qsTr("Kernel")
            supportingText: SystemInformation.kernelType + " " + SystemInformation.kernelVersion
        }

        InfoRow {
            text: qsTr("Fluo version")
            supportingText: SettingsApp.version
        }
    }
}
