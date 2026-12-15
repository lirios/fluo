// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import Liri.Settei
import io.liri.Fluo.Settings

ModulePage {
    title: qsTr("Mouse and touchpad")

    Settings {
        id: mouse

        schema: "io.liri.fluo.peripherals.mouse"
    }

    Settings {
        id: touchpad

        schema: "io.liri.fluo.peripherals.touchpad"
    }

    SettingsGroup {
        width: parent.width
        title: qsTr("Mouse")

        SliderRow {
            text: qsTr("Pointer speed")
            from: -1
            to: 1
            value: mouse.speed
            format: value => Math.round(value * 100) + "%"
            onMoved: value => mouse.speed = value
        }

        ComboRow {
            text: qsTr("Acceleration")
            value: mouse.accelProfile
            options: [
                {
                    value: 0,
                    text: qsTr("Device default")
                },
                {
                    value: 1,
                    text: qsTr("None")
                },
                {
                    value: 2,
                    text: qsTr("Adaptive")
                }
            ]
            onChosen: value => mouse.accelProfile = value
        }

        SwitchRow {
            text: qsTr("Natural scrolling")
            supportingText: qsTr("The content follows the wheel")
            checked: mouse.naturalScroll
            onSwitched: value => mouse.naturalScroll = value
        }

        SwitchRow {
            text: qsTr("Left-handed")
            supportingText: qsTr("Swap the left and right buttons")
            checked: mouse.leftHanded
            onSwitched: value => mouse.leftHanded = value
        }

        SwitchRow {
            text: qsTr("Middle click emulation")
            supportingText: qsTr("Press both buttons for a middle click")
            checked: mouse.middleClickEmulation
            onSwitched: value => mouse.middleClickEmulation = value
        }
    }

    SettingsGroup {
        width: parent.width
        title: qsTr("Touchpad")

        ComboRow {
            text: qsTr("Use touchpad")
            value: touchpad.sendEvents
            options: [
                {
                    value: 0,
                    text: qsTr("On")
                },
                {
                    value: 2,
                    text: qsTr("Off with a mouse plugged in")
                },
                {
                    value: 1,
                    text: qsTr("Off")
                }
            ]
            onChosen: value => touchpad.sendEvents = value
        }

        SliderRow {
            text: qsTr("Pointer speed")
            from: -1
            to: 1
            value: touchpad.speed
            format: value => Math.round(value * 100) + "%"
            onMoved: value => touchpad.speed = value
        }

        ComboRow {
            text: qsTr("Acceleration")
            value: touchpad.accelProfile
            options: [
                {
                    value: 0,
                    text: qsTr("Device default")
                },
                {
                    value: 1,
                    text: qsTr("None")
                },
                {
                    value: 2,
                    text: qsTr("Adaptive")
                }
            ]
            onChosen: value => touchpad.accelProfile = value
        }

        ComboRow {
            text: qsTr("Scrolling method")
            value: touchpad.scrollMethod
            options: [
                {
                    value: 0,
                    text: qsTr("Device default")
                },
                {
                    value: 1,
                    text: qsTr("Two fingers")
                },
                {
                    value: 2,
                    text: qsTr("Edge")
                },
                {
                    value: 3,
                    text: qsTr("Off")
                }
            ]
            onChosen: value => touchpad.scrollMethod = value
        }

        SwitchRow {
            text: qsTr("Natural scrolling")
            supportingText: qsTr("The content follows the fingers")
            checked: touchpad.naturalScroll
            onSwitched: value => touchpad.naturalScroll = value
        }

        SwitchRow {
            text: qsTr("Left-handed")
            supportingText: qsTr("Swap the left and right buttons")
            checked: touchpad.leftHanded
            onSwitched: value => touchpad.leftHanded = value
        }

        SwitchRow {
            text: qsTr("Disable while typing")
            checked: touchpad.disableWhileTyping
            onSwitched: value => touchpad.disableWhileTyping = value
        }

        ComboRow {
            text: qsTr("Right and middle click")
            value: touchpad.clickMethod
            options: [
                {
                    value: 0,
                    text: qsTr("Device default")
                },
                {
                    value: 1,
                    text: qsTr("By area pressed")
                },
                {
                    value: 2,
                    text: qsTr("By number of fingers")
                }
            ]
            onChosen: value => touchpad.clickMethod = value
        }

        SwitchRow {
            text: qsTr("Middle click emulation")
            supportingText: qsTr("Press both buttons for a middle click")
            checked: touchpad.middleClickEmulation
            onSwitched: value => touchpad.middleClickEmulation = value
        }
    }

    SettingsGroup {
        width: parent.width
        title: qsTr("Tapping")

        SwitchRow {
            text: qsTr("Tap to click")
            checked: touchpad.tapToClick
            onSwitched: value => touchpad.tapToClick = value
        }

        ComboRow {
            visible: touchpad.tapToClick
            text: qsTr("Two and three finger taps")
            value: touchpad.tapButtonMap
            options: [
                {
                    value: 0,
                    text: qsTr("Device default")
                },
                {
                    value: 1,
                    text: qsTr("Right, then middle click")
                },
                {
                    value: 2,
                    text: qsTr("Middle, then right click")
                }
            ]
            onChosen: value => touchpad.tapButtonMap = value
        }

        SwitchRow {
            visible: touchpad.tapToClick
            text: qsTr("Tap and drag")
            supportingText: qsTr("Tap, then hold the finger down to drag")
            checked: touchpad.tapAndDrag
            onSwitched: value => touchpad.tapAndDrag = value
        }

        SwitchRow {
            visible: touchpad.tapToClick && touchpad.tapAndDrag
            text: qsTr("Drag lock")
            supportingText: qsTr("Keep dragging after lifting the finger briefly")
            checked: touchpad.tapAndDragLock
            onSwitched: value => touchpad.tapAndDragLock = value
        }
    }
}
