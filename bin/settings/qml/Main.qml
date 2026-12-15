// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import Fluid as MD
import io.liri.Fluo.Settings

// The list of modules and the current one, side by side if there is room, else
// one of the two
MD.ApplicationWindow {
    id: window

    // The module that the user or a caller picked; empty for none
    property string selectedModule
    readonly property bool twoPane: MD.Breakpoints.fromWidth(width) >= MD.Breakpoints.Expanded
    // Two panes always show a module
    readonly property string shownModule: selectedModule || (twoPane ? ModuleRegistry.modules[0].moduleId : "")
    readonly property var shownEntry: ModuleRegistry.find(shownModule)

    function activate(moduleId: string) {
        if (moduleId)
            window.selectedModule = moduleId;
        window.visible = true;
        window.raise();
        window.requestActivate();
    }

    function back() {
        window.selectedModule = "";
    }

    title: !twoPane && shownEntry ? shownEntry.title : qsTr("Settings")
    width: 1000
    height: 700
    minimumWidth: 360
    minimumHeight: 480
    // Shown by the first request: an activated service has none yet
    visible: false

    Component.onCompleted: SettingsApp.start()

    Connections {
        target: SettingsApp

        function onActivationRequested(module: string) {
            window.activate(module);
        }
    }

    // An activated service that nobody asks anything does not linger
    Timer {
        interval: 30000
        running: SettingsApp.service && !window.visible
        onTriggered: Qt.quit()
    }

    // A module with a page of its own over its main one leaves that page first
    Shortcut {
        sequences: [StandardKey.Back, StandardKey.Cancel]
        enabled: page.item?.subpage === true || (!window.twoPane && window.selectedModule !== "")
        onActivated: {
            if (page.item?.subpage === true)
                page.item.closeSubpage();
            else
                window.back();
        }
    }

    ModuleList {
        id: moduleList

        anchors.top: parent.top
        anchors.bottom: parent.bottom
        anchors.left: parent.left
        width: window.twoPane ? 360 : parent.width
        visible: window.twoPane || window.shownModule === ""
        currentModule: window.twoPane ? window.shownModule : ""
        onModuleSelected: moduleId => window.selectedModule = moduleId
    }

    // One item tree for both layouts, so that resizing keeps the page
    Loader {
        id: page

        anchors.top: parent.top
        anchors.bottom: parent.bottom
        anchors.left: window.twoPane ? moduleList.right : parent.left
        anchors.right: parent.right
        visible: window.shownModule !== ""
        source: window.shownEntry?.source ?? ""
    }

    Binding {
        target: page.item
        property: "showBack"
        value: !window.twoPane
        when: page.item !== null
    }

    Connections {
        target: page.item

        function onBackRequested() {
            window.back();
        }
    }
}
