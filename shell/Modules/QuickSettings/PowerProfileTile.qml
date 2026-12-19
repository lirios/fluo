// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import Fluo.Services.Computer

import qs.Modules.StatusArea

// The active power profile; choosing another one is on its own page
FeatureTile {
    visible: Computer.powerProfilesAvailable
    text: qsTr("Power mode")
    supportingText: Computer.performanceDegraded !== "" ? SystemStatus.degradedShortText(Computer.performanceDegraded) : SystemStatus.profileName(Computer.powerProfile)
    iconName: SystemStatus.profileIcon(Computer.powerProfile)
    // Anything but the everyday one stands out
    checked: Computer.powerProfile !== "balanced"
    hasDetails: true
    onToggleRequested: detailsRequested()
}
