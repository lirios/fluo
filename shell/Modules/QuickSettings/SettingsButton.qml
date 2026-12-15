// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import Quickshell
import Fluid as MD

import qs.Modules.Shelf

// Opens the settings application, if installed
MD.IconButton {
    id: button

    readonly property var entry: DesktopEntries.applications.values.find(e => e.id === "io.liri.Fluo.Settings") ?? null

    signal closeRequested

    type: MD.IconButton.Type.Standard
    text: qsTr("Settings")
    icon.name: MD.Symbols.settings
    visible: entry !== null

    onClicked: {
        const application = button.entry;
        button.closeRequested();
        AppStarter.start(application, null);
    }
}
