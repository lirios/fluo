// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

pragma ComponentBehavior: Bound

import QtQuick
import Fluid as MD
import io.liri.Fluo.Settings

// A page to pick a locale, over the page of the module: the system default and
// the installed locales, which a search narrows down
Item {
    id: picker

    property string title
    // The locale codes to choose from
    property var locales: []
    // The locale of the system, which an empty code stands for
    property string systemLocale
    // The picked code; empty for the system default
    property string current
    // Whether to show how the locale writes dates, numbers and the like
    property bool preview
    property bool showBack

    // Beside the list in a wide window, as the other pages
    readonly property real margin: Math.max(16, (width - 640) / 2)
    readonly property var entries: locales.map(code => ({
                code: code,
                title: LocaleNames.title(code)
            })).sort((a, b) => a.title.localeCompare(b.title))
    readonly property var shown: {
        const wanted = search.text.trim().toLowerCase();
        const systemDefault = {
            code: "",
            title: qsTr("System default"),
            detail: picker.systemLocale ? LocaleNames.title(picker.systemLocale) : ""
        };
        if (!wanted)
            return [systemDefault].concat(entries);
        return entries.filter(entry => entry.title.toLowerCase().includes(wanted) || entry.code.toLowerCase().includes(wanted));
    }

    signal backRequested
    signal picked(string code)

    MD.AppBar {
        id: appBar

        anchors.top: parent.top
        anchors.left: parent.left
        anchors.right: parent.right
        title: picker.title
        scrollTarget: list
        navigationAction: MD.AppBarAction {
            text: qsTr("Back")
            icon.name: MD.Symbols.arrowBack
            onTriggered: picker.backRequested()
        }
    }

    MD.TextField {
        id: search

        anchors.top: appBar.bottom
        anchors.topMargin: 8
        x: picker.margin
        width: picker.width - 2 * picker.margin
        label: qsTr("Search by language, country or code")
        focus: true
    }

    ListView {
        id: list

        anchors.top: search.bottom
        anchors.topMargin: 8
        anchors.bottom: parent.bottom
        anchors.left: parent.left
        anchors.right: parent.right
        leftMargin: picker.margin
        rightMargin: picker.margin
        bottomMargin: 16
        boundsBehavior: Flickable.StopAtBounds
        clip: true
        model: picker.shown
        // The page is a Flickable too, for the scroll bar
        MD.ScrollBar.vertical: MD.ScrollBar {}

        header: FormatPreview {
            width: list.width - 2 * picker.margin
            // Not under a search, which has other things to show
            visible: picker.preview && search.text === ""
            height: visible ? implicitHeight + 16 : 0
            code: picker.current || picker.systemLocale
        }

        delegate: MD.ListItem {
            id: row

            required property var modelData

            width: list.width - 2 * picker.margin
            segmented: true
            text: modelData.title
            supportingText: modelData.detail || modelData.code
            checked: modelData.code === picker.current
            onClicked: picker.picked(modelData.code)

            trailing: MD.RadioButton {
                checked: row.checked
                autoExclusive: false
                focusPolicy: Qt.NoFocus
                Accessible.name: row.text
                onClicked: {
                    picker.picked(row.modelData.code);
                    // Shows the setting, even if it was not stored
                    checked = Qt.binding(() => row.checked);
                }
            }
        }

        MD.Label {
            anchors.centerIn: parent
            width: parent.width - 2 * picker.margin
            visible: list.count === 0
            horizontalAlignment: Text.AlignHCenter
            text: picker.locales.length === 0 ? qsTr("No locales are installed") : qsTr("Nothing matches the search")
            color: MD.Style.onSurfaceVariantColor
            wrapMode: Text.WordWrap
        }
    }
}
