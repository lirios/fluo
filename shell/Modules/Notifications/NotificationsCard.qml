// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Layouts
import Quickshell
import Quickshell.Services.Notifications
import Quickshell.Wayland
import Quickshell.Widgets

import Fluid as MD

MD.Card {
    id: card

    required property Notification notification
    property real defaultExpireTimeout: 10000

    // Last known content, kept while the card fades out after the
    // notification is gone
    property string appIcon
    property string summary
    property string body
    property var hints: ({})
    property var actionTexts: []
    property real expireTimeout: -1

    Binding on appIcon {
        when: card.notification
        value: card.notification ? card.notification.appIcon : ""
        restoreMode: Binding.RestoreNone
    }
    Binding on summary {
        when: card.notification
        value: card.notification ? card.notification.summary : ""
        restoreMode: Binding.RestoreNone
    }
    Binding on body {
        when: card.notification
        value: card.notification ? card.notification.body : ""
        restoreMode: Binding.RestoreNone
    }
    Binding on hints {
        when: card.notification
        value: card.notification ? card.notification.hints : ({})
        restoreMode: Binding.RestoreNone
    }
    Binding on expireTimeout {
        when: card.notification
        value: card.notification ? card.notification.expireTimeout : -1
        restoreMode: Binding.RestoreNone
    }
    Binding on actionTexts {
        when: card.notification
        value: {
            const texts = [];
            if (card.notification) {
                const actions = card.notification.actions;
                for (let i = 0; i < actions.length; i++)
                    texts.push(actions[i].text);
            }
            return texts;
        }
        restoreMode: Binding.RestoreNone
    }

    readonly property string iconSource: {
        //  If multiple image sources are supplied in the same call,
        // respect the precedence: image-data → image-path → app_icon → legacy icon_data
        // TODO: Handle image-data
        if (card.hints["image-path"])
            return card.hints["image-path"];
        if (card.appIcon !== "")
            return Quickshell.iconPath(card.appIcon, true);
        return "";
    }

    type: MD.Card.Elevated

    implicitWidth: ListView.view.width
    implicitHeight: Math.max(1, column.implicitHeight + 20)

    verticalPadding: MD.Tokens.measurement.space100

    // Our height can change right after creation (content arrives late):
    // make the view re-position the cards after us once the change settled
    onHeightChanged: Qt.callLater(() => {
        if (card.ListView.view)
            card.ListView.view.forceLayout();
    })

    // Auto dismiss after timeout
    Timer {
        id: expireTimer

        interval: card.expireTimeout < 0 ? card.defaultExpireTimeout : card.expireTimeout
        onTriggered: {
            if (notification)
                NotificationState.hidePopup(notification);
        }
    }

    // Pause the expire timer when hovered, resume when not hovered
    HoverHandler {
        onHoveredChanged: {
            if (hovered)
                expireTimer.stop();
            else if (!removeAnim.running && card.expireTimeout !== 0)
                expireTimer.restart();
        }
    }

    // Click to dismiss the notification
    TapHandler {
        onTapped: {
            if (notification)
                notification.dismiss();
        }
    }

    ColumnLayout {
        id: column

        width: card.availableWidth
        spacing: MD.Tokens.measurement.space100

        RowLayout {
            id: summaryRow

            Layout.alignment: Qt.AlignTop

            spacing: MD.Tokens.measurement.space100

            IconImage {
                Layout.alignment: Qt.AlignTop

                asynchronous: true
                implicitSize: MD.Tokens.iconButton.iconSizeLarge
                source: card.iconSource
                visible: status === Image.Ready
            }

            MD.Label {
                id: summaryLabel

                Layout.alignment: Qt.AlignTop

                typescale: MD.Tokens.typescale.titleMedium
                text: card.summary
            }
        }

        MD.Label {
            id: bodyLabel

            Layout.alignment: Qt.AlignTop
            Layout.fillWidth: true

            typescale: MD.Tokens.typescale.bodyMedium
            text: card.body
            textFormat: MD.Label.StyledText
            visible: text !== ""
            wrapMode: MD.Label.Wrap
            maximumLineCount: 3
            elide: MD.Label.ElideRight

            onLinkActivated: link => {
                Qt.openUrlExternally(link);
            }
        }

        RowLayout {
            id: actionsRow

            visible: card.actionTexts.length > 0

            Layout.alignment: Qt.AlignTop

            spacing: MD.Tokens.measurement.space100

            Repeater {
                model: card.actionTexts
                delegate: MD.Button {
                    required property int index
                    required property string modelData

                    text: modelData
                    onClicked: {
                        if (notification) {
                            notification.actions[index].invoke();

                            if (!notification.resident) {
                                expireTimer.stop();
                                notification.dismiss();
                            }
                        }
                    }
                }
            }
        }
    }

    // This allows us to animate the card's horizontal position without affecting the ListView layout
    transform: Translate {
        id: translateTransform
        x: 0
    }

    // Set the transform origin to the center for animations
    transformOrigin: Item.Center

    // Keep the card alive until the exit animation has finished
    ListView.delayRemove: removeAnim.running

    ListView.onAdd: {
        translateTransform.x = card.width / 4;
        card.scale = 0.92;
        card.opacity = 0.0;
        addAnim.start();
        // A timeout of zero means that the popup stays until dismissed
        if (card.expireTimeout !== 0)
            expireTimer.start();
    }
    ListView.onRemove: {
        expireTimer.stop();
        removeAnim.start();
    }

    // Enter animation (Slide + Scale Spring)
    ParallelAnimation {
        id: addAnim

        SpringAnimation {
            target: translateTransform
            property: "x"
            to: 0
            spring: 3.5
            damping: 0.28
            epsilon: 0.25
        }
        SpringAnimation {
            target: card
            property: "scale"
            to: 1
            spring: 3.5
            damping: 0.28
            epsilon: 0.005
        }
        NumberAnimation {
            target: card
            property: "opacity"
            to: 1
            duration: 150
            easing.type: Easing.OutCubic
        }
    }

    // Exit animation (Slide Out + Fade)
    ParallelAnimation {
        id: removeAnim

        NumberAnimation {
            target: translateTransform
            property: "x"
            to: card.width / 4
            duration: 150
            easing.type: Easing.InCubic
        }
        NumberAnimation {
            target: card
            property: "opacity"
            to: 0.0
            duration: 120
            easing.type: Easing.InQuad
        }
    }
}
