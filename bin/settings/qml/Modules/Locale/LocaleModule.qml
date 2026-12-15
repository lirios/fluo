// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

pragma ComponentBehavior: Bound

import QtQuick
import Fluid as MD
import Liri.Settei
import io.liri.Fluo.Settings

// Region and language: the page with the two settings, and over it the page
// to pick the locale of one of them
Item {
    id: module

    // Whether there is a list of modules to go back to
    property bool showBack
    // "language" or "formats" while its page shows
    property string picking
    // Read when the module opens: they do not change meanwhile
    property string systemLocale
    property var installed: []
    readonly property bool subpage: picking !== ""

    signal backRequested

    function closeSubpage() {
        module.picking = "";
    }

    // The locale of a setting, the system's if it has none
    function describe(code: string): string {
        if (code)
            return LocaleNames.title(code);
        return module.systemLocale ? qsTr("System default · %1").arg(LocaleNames.title(module.systemLocale)) : qsTr("System default");
    }

    Component.onCompleted: {
        module.systemLocale = SettingsApp.systemLocale();
        module.installed = SettingsApp.installedLocales();
    }

    Settings {
        id: settings

        schema: "io.liri.fluo.locale"
    }

    ModulePage {
        anchors.fill: parent
        visible: !module.subpage
        title: qsTr("Region & Language")
        showBack: module.showBack
        onBackRequested: module.backRequested()

        SettingsGroup {
            width: parent.width

            MD.ListItem {
                width: parent?.width ?? 0
                segmented: true
                text: qsTr("Language")
                supportingText: module.describe(settings.language)
                trailing: MD.Symbol {
                    name: MD.Symbols.chevronRight
                }
                onClicked: module.picking = "language"
            }

            MD.ListItem {
                width: parent?.width ?? 0
                segmented: true
                text: qsTr("Formats")
                supportingText: module.describe(settings.region)
                trailing: MD.Symbol {
                    name: MD.Symbols.chevronRight
                }
                onClicked: module.picking = "formats"
            }
        }

        MD.Label {
            width: parent.width
            leftPadding: 16
            rightPadding: 16
            text: qsTr("Changes apply to the applications that you start afterwards.")
            typescale: MD.Tokens.typescale.bodyMedium
            color: MD.Style.onSurfaceVariantColor
            wrapMode: Text.WordWrap
        }
    }

    Loader {
        anchors.fill: parent
        active: module.subpage

        sourceComponent: LocalePicker {
            readonly property bool language: module.picking === "language"

            title: language ? qsTr("Language") : qsTr("Formats")
            locales: module.installed
            systemLocale: module.systemLocale
            current: language ? settings.language : settings.region
            preview: !language
            showBack: true
            onBackRequested: module.closeSubpage()
            onPicked: code => {
                if (language)
                    settings.language = code;
                else
                    settings.region = code;
            }
        }
    }
}
