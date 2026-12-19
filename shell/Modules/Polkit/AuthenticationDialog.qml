// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Layouts
import Quickshell
import Quickshell.Services.Polkit
import Fluid as MD
import Fluo.Services.AccountsService

import qs.Components
import qs.Modules.Login

// The polkit authentication agent of the session, and the dialog in which it
// asks the user to authenticate. What the dialog shows is copied from the
// request, so that it keeps it while fading out.
ModalDialog {
    id: dialog

    // The request being asked, null when there is none
    property AuthFlow flow: null
    // Who may authenticate, as {userName, displayName}, in the order of
    // flow.identities
    property var users: []
    property int currentUser: -1
    readonly property string userName: users[currentUser]?.userName ?? ""
    readonly property string displayName: users[currentUser]?.displayName ?? ""
    property url picture
    // What PAM asks for, and what it says
    property bool responseRequired: false
    property string prompt
    property bool secret: true
    property string message
    property bool messageIsError: false
    // The last answer was wrong
    property bool failed: false

    // Takes up the request of the agent, or closes the dialog when there is none
    function start() {
        const flow = agent.flow;
        if (flow === dialog.flow)
            return;
        if (!flow) {
            dialog.finish();
            return;
        }

        const users = [];
        for (const identity of flow.identities) {
            // The display name of a user is the GECOS field, with the full
            // name before the first comma
            users.push({
                "userName": identity.string,
                "displayName": identity.displayName.split(",")[0] || identity.string
            });
        }

        dialog.flow = flow;
        dialog.title = qsTr("Authentication required");
        dialog.text = flow.message;
        dialog.failed = false;
        passwordField.reset();
        dialog.users = users;

        const ownName = Accounts.currentUser?.userName ?? Quickshell.env("USER");
        const own = users.findIndex(user => user.userName === ownName);
        dialog.selectUser(own < 0 ? 0 : own);
        userMenu.currentIndex = dialog.currentUser;

        dialog.readFlow();
        dialog.present();
    }

    function readFlow() {
        const flow = dialog.flow;
        if (!flow)
            return;
        dialog.responseRequired = flow.isResponseRequired;
        // There is no prompt between an answer and the next question
        if (flow.isResponseRequired) {
            dialog.prompt = flow.inputPrompt.replace(/\s*:\s*$/, "");
            dialog.secret = !flow.responseVisible;
        }
        dialog.message = flow.supplementaryMessage;
        dialog.messageIsError = flow.supplementaryIsError;
    }

    function present() {
        // Waits for a dialog that does not give way
        if (!dialog.flow || dialog.opened || (ModalState.current && !ModalState.current.yields))
            return;
        if (dialog.open())
            Qt.callLater(() => passwordField.forceActiveFocus(Qt.TabFocusReason));
    }

    function selectUser(index: int) {
        // The request may be gone while the dialog fades out
        if (!dialog.flow)
            return;
        dialog.currentUser = index;
        // This starts the authentication again, when it is another user
        dialog.flow.selectedIdentity = dialog.flow.identities[index];
        dialog.failed = false;

        const current = Accounts.currentUser;
        if (current && current.userName === dialog.userName) {
            dialog.picture = current.iconSource;
        } else {
            dialog.picture = "";
            Accounts.findUserByName(dialog.userName);
        }
    }

    function submit() {
        if (!dialog.flow || !dialog.responseRequired)
            return;
        dialog.failed = false;
        dialog.flow.submit(passwordField.text);
        passwordField.text = "";
    }

    function finish() {
        dialog.flow = null;
        dialog.close();
        passwordField.text = "";
    }

    function cancel() {
        const flow = dialog.flow;
        dialog.finish();
        flow?.cancelAuthenticationRequest();
    }

    symbol: MD.Symbols.lock
    // A press outside is too easy to make by accident
    closePolicy: ClosePolicy.CloseOnEscape

    onDismissed: dialog.cancel()

    Component.onCompleted: dialog.start()

    actions: [
        MD.Button {
            type: MD.Button.Text
            text: qsTr("Cancel")
            onClicked: dialog.cancel()
        },
        MD.Button {
            type: MD.Button.Text
            text: qsTr("Authenticate")
            enabled: dialog.responseRequired
            onClicked: dialog.submit()
        }
    ]

    RowLayout {
        Layout.fillWidth: true

        spacing: MD.Tokens.measurement.space200

        ProfilePicture {
            Layout.preferredWidth: MD.Tokens.measurement.space500
            Layout.preferredHeight: MD.Tokens.measurement.space500

            source: dialog.picture
            name: dialog.displayName
        }

        MD.Label {
            Layout.fillWidth: true

            text: dialog.displayName
            textFormat: Text.PlainText
            typescale: MD.Tokens.typescale.titleMedium
            elide: Text.ElideRight
            visible: dialog.users.length < 2
        }

        MD.ExposedDropdownMenu {
            id: userMenu

            Layout.fillWidth: true

            label: qsTr("User")
            model: dialog.users.map(user => user.displayName)
            visible: dialog.users.length > 1
            onActivated: index => {
                dialog.selectUser(index);
                passwordField.reset();
            }
        }
    }

    PasswordField {
        id: passwordField

        Layout.fillWidth: true
        Layout.preferredWidth: 360

        label: dialog.prompt || qsTr("Password")
        placeholderText: ""
        secret: dialog.secret
        submitButton: false
        // Not disabled while waiting, so that Escape still works
        readOnly: !dialog.responseRequired
        supportingText: dialog.responseRequired ? "" : qsTr("Authenticating...")
        failed: dialog.failed

        onAccepted: dialog.submit()
        onTextChanged: {
            if (text !== "")
                dialog.failed = false;
        }
    }

    // Such as how to use a fingerprint reader, which comes with no question
    MD.Label {
        Layout.fillWidth: true

        text: dialog.message
        textFormat: Text.PlainText
        typescale: MD.Tokens.typescale.bodySmall
        color: dialog.messageIsError ? MD.Style.errorColor : MD.Style.onSurfaceVariantColor
        wrapMode: MD.Label.Wrap
        maximumLineCount: 4
        visible: text !== ""
    }

    PolkitAgent {
        id: agent

        onFlowChanged: dialog.start()
    }

    Connections {
        target: dialog.flow

        function onIsResponseRequiredChanged() {
            dialog.readFlow();
        }

        function onInputPromptChanged() {
            dialog.readFlow();
        }

        function onResponseVisibleChanged() {
            dialog.readFlow();
        }

        function onSupplementaryMessageChanged() {
            dialog.readFlow();
        }

        function onSupplementaryIsErrorChanged() {
            dialog.readFlow();
        }

        // PAM starts again by itself
        function onAuthenticationFailed() {
            passwordField.reset();
            dialog.failed = true;
        }
    }

    Connections {
        target: Accounts

        function onUserFound(user: var) {
            if (user && user.userName === dialog.userName)
                dialog.picture = user.iconSource;
        }
    }

    // Comes up once the dialog that was in the way is closed
    Connections {
        target: ModalState

        function onCurrentChanged() {
            // Later, as one dialog may be handing over to another
            if (!ModalState.current)
                Qt.callLater(dialog.present);
        }
    }
}
