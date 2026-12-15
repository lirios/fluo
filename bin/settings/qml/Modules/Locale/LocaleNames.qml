// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

pragma Singleton

import QtQuick

// How a locale code, such as it_IT.UTF-8, is shown: in its own language
QtObject {
    function capitalized(text: string): string {
        return text.charAt(0).toLocaleUpperCase() + text.slice(1);
    }

    function language(code: string): string {
        const locale = Qt.locale(code);
        return capitalized(locale.nativeLanguageName || locale.name);
    }

    function territory(code: string): string {
        return capitalized(Qt.locale(code).nativeTerritoryName);
    }

    // The language, and the territory if it has one: Italiano (Italia)
    function title(code: string): string {
        const territory = LocaleNames.territory(code);
        return territory ? qsTr("%1 (%2)").arg(LocaleNames.language(code)).arg(territory) : LocaleNames.language(code);
    }
}
