// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import Fluo.Services.Screens
import io.liri.Fluo.Settings

// The settings of a screen, which are not applied yet
SettingsGroup {
    id: group

    required property string name
    required property string modelName
    required property bool builtIn
    required property bool shown
    required property bool lastOn
    required property var resolution
    required property var resolutions
    required property int refreshRate
    required property var refreshRates
    required property real scaleFactor
    required property var scaleFactors
    required property int orientation

    // How the screen itself was turned: the numbers are those of the picture,
    // which turns the other way
    readonly property list<string> orientations: [qsTr("Normal"), qsTr("Turned right"), qsTr("Upside down"), qsTr("Turned left"), qsTr("Mirrored"), qsTr("Mirrored, turned right"), qsTr("Mirrored, upside down"), qsTr("Mirrored, turned left")]

    function hertz(rate: int): string {
        const rounded = Math.round(rate / 10) / 100;
        return qsTr("%1 Hz").arg(rounded.toLocaleString(Qt.locale(), "f", Number.isInteger(rounded) ? 0 : 2));
    }

    title: ScreenNames.title(name, modelName, builtIn)

    SwitchRow {
        visible: Screens.screens.count > 1
        enabled: !group.lastOn
        text: qsTr("Use this display")
        supportingText: group.lastOn ? qsTr("One display has to stay on") : ""
        checked: group.shown
        onSwitched: value => Screens.setEnabled(group.name, value)
    }

    ComboRow {
        visible: group.shown
        text: qsTr("Resolution")
        value: Array.from(group.resolutions).findIndex(size => size.width === group.resolution.width && size.height === group.resolution.height)
        options: Array.from(group.resolutions, (size, index) => ({
                    value: index,
                    text: ScreenNames.resolution(size)
                }))
        onChosen: value => Screens.setResolution(group.name, group.resolutions[value].width, group.resolutions[value].height)
    }

    ComboRow {
        visible: group.shown
        text: qsTr("Refresh rate")
        value: group.refreshRate
        options: Array.from(group.refreshRates, rate => ({
                    value: rate,
                    text: group.hertz(rate)
                }))
        onChosen: value => Screens.setRefreshRate(group.name, value)
    }

    ComboRow {
        visible: group.shown
        text: qsTr("Scale")
        value: Array.from(group.scaleFactors).indexOf(group.scaleFactor)
        options: Array.from(group.scaleFactors, (scale, index) => ({
                    value: index,
                    text: qsTr("%1%").arg(Math.round(scale * 100))
                }))
        onChosen: value => Screens.setScale(group.name, group.scaleFactors[value])
    }

    ComboRow {
        visible: group.shown
        text: qsTr("Orientation")
        value: group.orientation
        // Nobody needs a mirrored picture, but a tool may have set one
        options: group.orientations.map((text, index) => ({
                    value: index,
                    text: text
                })).filter(option => option.value < 4 || option.value === group.orientation)
        onChosen: value => Screens.setTransform(group.name, value)
    }
}
