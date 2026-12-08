// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import Fluid as MD

import qs.Modules.Lock

MD.IconButton {
    id: button

    signal closeRequested

    type: MD.IconButton.Type.Standard
    text: qsTr("Lock")
    icon.name: MD.Symbols.lock

    onClicked: {
        button.closeRequested();
        LockScreenState.lock();
    }
}
