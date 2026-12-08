// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

pragma ComponentBehavior: Bound

import QtQuick
import Quickshell
import Quickshell.Wayland
import Fluid as MD

import qs.Theme
import qs.Components
import "AppLauncher.js" as AppLauncher
import "TaskTracker.js" as TaskTracker

Popup {
    id: popup

    // Animations of the icons appearing and disappearing, which shrink to
    // this scale while fading out
    readonly property real hiddenIconScale: 0.8

    component IconAnimation: NumberAnimation {
        duration: MD.Tokens.motion.animation.expressiveFastEffects.duration
        easing.type: Easing.BezierSpline
        easing.bezierCurve: MD.Tokens.motion.animation.expressiveFastEffects.bezierCurve
    }

    // Height of the screen area above the shelf, which the popup must fit in
    required property real availableHeight

    // As many rows as fit, after the search field, the dots and the padding
    readonly property int rows: {
        const padding = MD.Tokens.measurement.space300 + popup.shadowMargin;
        const gridHeight = availableHeight - searchField.height - pageIndicatorArea.height - column.spacing * 2 - padding * 2;
        return Math.max(1, Math.min(Theme.launcherMaxRows, Math.floor(gridHeight / Theme.launcherCellHeight)));
    }

    // Applications matching the search, spread over pages of the grid
    readonly property var apps: AppLauncher.listEntries(DesktopEntries.applications.values, searchField.text)
    readonly property int pageSize: Theme.launcherColumns * rows
    readonly property int pageCount: Math.ceil(apps.length / pageSize)

    // Windows of the running applications, see TaskTracker.applicationKey()
    readonly property var runningApps: TaskTracker.groupByApplication(ToplevelManager.toplevels.values, DesktopEntries.applications.values, name => DesktopEntries.heuristicLookup(name))

    // Selected application, as an index into apps
    property int currentIndex: 0

    // Icons animate as the search changes, but not while the popup opens
    property bool animate: false

    // Centered above the item that opens it
    anchor.edges: Edges.Top
    anchor.gravity: Edges.Top

    // Focuses the application if it is already running, starts it otherwise
    function launch(entry) {
        const toplevels = TaskTracker.toplevelsOf(TaskTracker.normalize(entry.id), ToplevelManager.toplevels.values, DesktopEntries.applications.values, name => DesktopEntries.heuristicLookup(name));

        // Closed first: the popup grab must be gone before focus moves
        popup.visible = false;

        if (toplevels.length > 0) {
            const toplevel = TaskTracker.focusTarget(toplevels);
            toplevel.minimized = false;
            toplevel.activate();
        } else {
            popup.start(entry);
        }
    }

    // Single instance applications only open another window through their
    // "new-window" action; the others by being started again
    function openNewWindow(entry) {
        popup.visible = false;
        popup.start(Array.from(entry.actions ?? []).find(a => a.id === "new-window") ?? entry);
    }

    // Takes a desktop entry or one of its actions
    function start(launchable) {
        const command = AppLauncher.buildCommand(launchable);
        if (command)
            Quickshell.execDetached(command);
    }

    // Selects an application and turns to its page; out of range is ignored
    function select(index) {
        if (index < 0 || index >= popup.apps.length)
            return;

        popup.currentIndex = index;
        pager.currentIndex = Math.floor(index / popup.pageSize);
    }

    function showPage(page) {
        popup.select(page * popup.pageSize);
    }

    // Applies pending model changes first, then jumps back without scrolling
    // through the pages
    function selectFirst() {
        pager.forceLayout();
        popup.currentIndex = 0;
        pager.currentIndex = 0;
        pager.positionViewAtBeginning();
    }

    // The selection may not be on the shown page anymore
    onPageSizeChanged: Qt.callLater(popup.selectFirst)

    // Every opening starts from an empty search on the first page
    onVisibleChanged: {
        if (!visible)
            return;

        searchField.clear();
        popup.animate = false;
        popup.selectFirst();
        searchField.forceActiveFocus();
    }

    Column {
        id: column

        width: Theme.launcherWidth
        spacing: MD.Tokens.measurement.space200

        MD.TextField {
            id: searchField

            width: parent.width
            fieldStyle: MD.TextField.Outlined
            placeholderText: qsTr("Search apps")
            leading: Component {
                MD.Symbol {
                    name: MD.Symbols.search
                    color: searchField.leadingContentColor
                    Accessible.ignored: true
                }
            }

            onTextChanged: {
                popup.animate = true;
                Qt.callLater(popup.selectFirst);
            }
            onAccepted: {
                const entry = popup.apps[popup.currentIndex];
                if (entry)
                    popup.launch(entry);
            }

            // The field keeps the focus and drives the grid selection.
            // Left and right move the text cursor once something is typed.
            Keys.onUpPressed: popup.select(popup.currentIndex - Theme.launcherColumns)
            Keys.onDownPressed: popup.select(popup.currentIndex + Theme.launcherColumns)
            Keys.onLeftPressed: event => {
                if (text === "")
                    popup.select(popup.currentIndex - 1);
                else
                    event.accepted = false;
            }
            Keys.onRightPressed: event => {
                if (text === "")
                    popup.select(popup.currentIndex + 1);
                else
                    event.accepted = false;
            }
            Keys.onPressed: event => {
                if (event.key === Qt.Key_PageUp)
                    popup.showPage(pager.currentIndex - 1);
                else if (event.key === Qt.Key_PageDown)
                    popup.showPage(pager.currentIndex + 1);
                else
                    return;
                event.accepted = true;
            }
            // With nothing to clear, the popup gets it
            Keys.onEscapePressed: event => {
                if (text === "")
                    event.accepted = false;
                else
                    clear();
            }
        }

        ListView {
            id: pager

            width: parent.width
            height: popup.rows * Theme.launcherCellHeight

            orientation: ListView.Horizontal
            snapMode: ListView.SnapOneItem
            highlightRangeMode: ListView.StrictlyEnforceRange
            highlightMoveDuration: MD.Tokens.motion.duration.medium2
            boundsBehavior: Flickable.StopAtBounds
            clip: true

            // Pages are added and removed one by one rather than reset, and the
            // first one stays even when empty, so that icons can animate
            model: ScriptModel {
                values: Array.from({
                    length: Math.max(1, popup.pageCount)
                }, (_, i) => i)
            }

            // Swiping to another page moves the selection there, so that
            // it is always visible
            onCurrentIndexChanged: {
                if (currentIndex >= 0 && Math.floor(popup.currentIndex / popup.pageSize) !== currentIndex)
                    popup.currentIndex = currentIndex * popup.pageSize;
            }

            delegate: GridView {
                id: page

                required property int index
                readonly property int firstIndex: index * popup.pageSize

                width: pager.width
                height: pager.height
                cellWidth: Math.floor(width / Theme.launcherColumns)
                cellHeight: Theme.launcherCellHeight

                // Pages are turned by the pager
                interactive: false

                model: ScriptModel {
                    values: popup.apps.slice(page.firstIndex, page.firstIndex + popup.pageSize)
                }

                delegate: LauncherDelegate {
                    required property DesktopEntry modelData
                    required property int index
                    readonly property var toplevels: popup.runningApps[TaskTracker.normalize(modelData?.id)] ?? []

                    width: page.cellWidth
                    height: page.cellHeight

                    text: modelData?.name ?? ""
                    iconSource: Quickshell.iconPath(modelData?.icon ?? "", "application-x-executable")
                    running: toplevels.length > 0
                    active: toplevels.some(t => t.activated)
                    minimized: running && toplevels.every(t => t.minimized)
                    // The index is -1 while being removed
                    highlighted: index >= 0 && popup.currentIndex === page.firstIndex + index

                    onClicked: popup.launch(modelData)
                    onMiddleClicked: popup.openNewWindow(modelData)
                }

                add: Transition {
                    enabled: popup.animate

                    IconAnimation {
                        property: "opacity"
                        from: 0
                        to: 1
                    }
                    IconAnimation {
                        property: "scale"
                        from: popup.hiddenIconScale
                        to: 1
                    }
                }

                remove: Transition {
                    enabled: popup.animate

                    IconAnimation {
                        property: "opacity"
                        to: 0
                    }
                    IconAnimation {
                        property: "scale"
                        to: popup.hiddenIconScale
                    }
                }

                // Icons making room for others. They also complete a fade that
                // the move has interrupted.
                displaced: Transition {
                    enabled: popup.animate

                    NumberAnimation {
                        properties: "x,y"
                        duration: MD.Tokens.motion.animation.expressiveFastSpatial.duration
                        easing.type: Easing.BezierSpline
                        easing.bezierCurve: MD.Tokens.motion.animation.expressiveFastSpatial.bezierCurve
                    }

                    IconAnimation {
                        properties: "opacity,scale"
                        to: 1
                    }
                }

                move: displaced
            }

            // One page per wheel notch, instead of free scrolling
            MouseArea {
                property real delta: 0

                anchors.fill: parent
                acceptedButtons: Qt.NoButton

                onWheel: wheel => {
                    delta += wheel.angleDelta.y || wheel.angleDelta.x;
                    if (Math.abs(delta) < 120)
                        return;
                    popup.showPage(pager.currentIndex - Math.sign(delta));
                    delta = 0;
                }
            }

            MD.Label {
                anchors.centerIn: parent
                text: qsTr("No results")
                color: MD.Style.onSurfaceVariantColor
                visible: popup.apps.length === 0
            }
        }

        // Takes the same room with one page or none, so the popup doesn't
        // resize while searching: Column skips items without a size, which
        // the indicator is when nothing matches
        Item {
            id: pageIndicatorArea

            width: parent.width
            height: pageIndicator.targetSize

            PageIndicator {
                id: pageIndicator

                anchors.horizontalCenter: parent.horizontalCenter

                interactive: true
                count: popup.pageCount
                currentIndex: pager.currentIndex
                visible: count > 1

                onCurrentIndexChanged: {
                    if (currentIndex !== pager.currentIndex)
                        popup.showPage(currentIndex);
                }
            }
        }
    }
}
