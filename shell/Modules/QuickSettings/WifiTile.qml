// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import Quickshell.Networking

import qs.Modules.StatusArea

FeatureTile {
    text: qsTr("Wi-Fi")
    supportingText: !Networking.wifiEnabled ? qsTr("Off") : SystemStatus.wifiNetwork?.name ?? qsTr("Not connected")
    iconName: SystemStatus.wifiIcon()
    checked: Networking.wifiEnabled
    hasDetails: true
    visible: SystemStatus.wifiDevice !== null
    onToggleRequested: Networking.wifiEnabled = !Networking.wifiEnabled
}
