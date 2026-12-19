// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

pragma ComponentBehavior: Bound

import QtQuick

import Fluo.Services.Brightness

import qs.Modules.StatusArea
import qs.Theme

// Quick settings bubble: a main page with toggles and sliders, and detail pages
// opened from it
StatusPopup {
    id: popup

    // Name of the detail page shown, empty for the main page
    property string page

    // Every opening starts from the main page
    onVisibleChanged: {
        if (!visible) {
            page = "";
            return;
        }

        Brightness.refresh();
    }

    Item {
        width: Theme.quickSettingsWidth
        height: popup.page === "" ? mainPage.implicitHeight : Math.max(mainPage.implicitHeight, 360)

        MainPage {
            id: mainPage

            width: parent.width
            visible: popup.page === ""
            onPageRequested: name => popup.page = name
            onCloseRequested: popup.visible = false
        }

        // Created when shown, so that scanning stops when left
        Loader {
            anchors.fill: parent
            active: popup.visible && popup.page !== ""
            sourceComponent: {
                switch (popup.page) {
                case "network":
                    return networkPage;
                case "bluetooth":
                    return bluetoothPage;
                case "audio":
                    return audioPage;
                case "power":
                    return powerPage;
                case "power-profile":
                    return powerProfilePage;
                }
                return null;
            }
        }
    }

    Component {
        id: networkPage

        NetworkPage {
            onBack: popup.page = ""
        }
    }

    Component {
        id: bluetoothPage

        BluetoothPage {
            onBack: popup.page = ""
        }
    }

    Component {
        id: audioPage

        AudioPage {
            onBack: popup.page = ""
            onCloseRequested: popup.visible = false
        }
    }

    Component {
        id: powerProfilePage

        PowerProfilePage {
            onBack: popup.page = ""
        }
    }

    Component {
        id: powerPage

        PowerPage {
            onBack: popup.page = ""
            onCloseRequested: popup.visible = false
        }
    }
}
