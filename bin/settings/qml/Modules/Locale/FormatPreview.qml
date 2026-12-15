// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import io.liri.Fluo.Settings

// How a locale writes dates, times, numbers and the like
SettingsGroup {
    id: preview

    // The locale code; the application's own locale if it is empty
    property string code
    readonly property var locale: code ? Qt.locale(code) : Qt.locale()
    readonly property date now: new Date()

    function measurement(system: int): string {
        switch (system) {
        case Locale.MetricSystem:
            return qsTr("Metric");
        case Locale.ImperialUKSystem:
            return qsTr("Imperial (UK)");
        case Locale.ImperialUSSystem:
            return qsTr("Imperial (US)");
        case Locale.ImperialSystem:
            return qsTr("Imperial");
        }
        return qsTr("Unknown");
    }

    title: qsTr("Preview")

    InfoRow {
        overline: qsTr("Date")
        text: preview.now.toLocaleDateString(preview.locale, Locale.LongFormat)
    }

    InfoRow {
        overline: qsTr("Time")
        text: preview.now.toLocaleTimeString(preview.locale, Locale.ShortFormat)
    }

    InfoRow {
        overline: qsTr("Numbers")
        text: Number(1234567.89).toLocaleString(preview.locale)
    }

    InfoRow {
        id: currency

        overline: qsTr("Currency")
        text: {
            const name = preview.locale.currencySymbol(Locale.CurrencyDisplayName);
            const code = preview.locale.currencySymbol(Locale.CurrencyIsoCode);
            return name && code ? qsTr("%1 (%2)").arg(name).arg(code) : name;
        }
        visible: currency.text !== ""
    }

    InfoRow {
        overline: qsTr("Measurement")
        text: preview.measurement(preview.locale.measurementSystem)
    }
}
