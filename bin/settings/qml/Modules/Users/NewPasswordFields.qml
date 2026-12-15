// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import Fluid as MD

// A new password, typed twice
Column {
    id: fields

    readonly property string password: first.text
    readonly property bool valid: first.text !== "" && first.text === second.text

    signal edited

    function clear() {
        first.clear();
        second.clear();
    }

    spacing: 8

    MD.TextField {
        id: first

        width: parent.width
        label: qsTr("New password")
        echoMode: TextInput.Password
        onTextEdited: fields.edited()
    }

    MD.TextField {
        id: second

        width: parent.width
        label: qsTr("Repeat the new password")
        echoMode: TextInput.Password
        // Not while it is still being typed
        error: text !== "" && !(activeFocus ? first.text.startsWith(text) : first.text === text)
        errorText: qsTr("The passwords do not match")
        onTextEdited: fields.edited()
    }
}
