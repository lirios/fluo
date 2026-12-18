// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

pragma Singleton

import QtQuick
import Quickshell
import Quickshell.Io
import Quickshell.Services.Greetd
import Fluo.Services.AccountsService

// The conversation with greetd. It opens a session for the chosen user as
// soon as there is one, which makes greetd run PAM and ask its questions, and
// answers them as the user types. When PAM is satisfied, the greeter starts
// the session and quits, and greetd takes over.
Singleton {
    id: state

    // The sessions to choose from, as fluo-session lists them: see
    // docs/architecture/greeter.md. Without it there is only Fluo.
    readonly property var sessions: {
        const list = Quickshell.env("FLUO_GREETER_SESSIONS");
        if (list)
            return JSON.parse(list);
        return [
            {
                id: "fluo",
                name: "Fluo",
                command: [Quickshell.env("FLUO_GREETER_SESSION") || "fluo-session"],
                environment: []
            }
        ];
    }
    // The one picked in the menu, and the one of the last login
    property string chosenSession: ""
    property string lastSession: ""
    // The one that starts, which without a choice is the last one, or Fluo
    readonly property var session: findSession(chosenSession) ?? findSession(lastSession) ?? sessions[0]

    // The accounts to log in to, oldest first
    readonly property var users: {
        const list = [];
        const count = Accounts.users.count;
        for (let row = 0; row < count; ++row) {
            const user = Accounts.users.get(row);
            if (!user.systemAccount)
                list.push(user);
        }
        return list.sort((a, b) => a.userId - b.userId);
    }

    // The account that logs in
    property string userName: ""
    readonly property var account: findAccount(userName)
    readonly property string displayName: account?.displayName || userName

    // What PAM asks now, when it waits for an answer
    property string prompt: ""
    // Whether the answer is shown as typed, like a user name, and not hidden
    property bool echo: false
    property bool waiting: false
    // What PAM said that needs no answer
    property string message: ""
    property bool failed: false
    property string errorMessage: ""
    readonly property bool busy: Greetd.state === GreetdState.Authenticating && !waiting || Greetd.state === GreetdState.Launching

    // Set when greetd is not there, since nothing can log in then
    readonly property bool available: Greetd.available
    readonly property string unavailableMessage: qsTr("The greeter was not started by greetd")

    // Whether an answer was given to this session, to launch once PAM is done
    // and not before the user said anything for a password-less account
    property bool answered: false

    function findAccount(name: string): var {
        return state.users.find(user => user.userName === name) ?? null;
    }

    function findSession(id: string): var {
        return state.sessions.find(session => session.id === id) ?? null;
    }

    function chooseSession(id: string) {
        state.chosenSession = id;
    }

    // Whether the user picked an account, or answered for one
    property bool chosen: false

    // Until then it is the first account, even if the list is still growing
    function selectDefault() {
        if (!state.chosen && state.users.length > 0)
            state.selectUser(state.users[0].userName);
    }

    onUsersChanged: selectDefault()
    Component.onCompleted: selectDefault()

    function pickUser(name: string) {
        state.chosen = true;
        state.selectUser(name);
    }

    // The account greetd has a session open for
    property string openName: ""
    // Whether greetd still owes an answer. A second request would have it sent
    // two answers together, of which Quickshell reads only the first, so the
    // session is not changed until it arrives.
    property bool pending: false

    function selectUser(name: string) {
        if (name !== state.userName) {
            reset();
            state.userName = name;
        }
        state.sync();
    }

    // Brings greetd's session in line with the chosen account. It is called
    // again after whatever stops it is over.
    function sync() {
        if (!Greetd.available || state.pending)
            return;
        if (Greetd.state !== GreetdState.Inactive) {
            if (state.openName === state.userName)
                return;
            state.openName = "";
            Greetd.cancelSession();
            syncTimer.restart();
        } else if (!syncTimer.running && state.userName) {
            state.openName = state.userName;
            state.pending = true;
            Greetd.createSession(state.userName);
        }
    }

    // Whether an answer of greetd is for an account that is no longer chosen
    function stale(): bool {
        if (state.openName === state.userName)
            return false;
        state.sync();
        return true;
    }

    // greetd needs a moment to close a session before it opens the next
    Timer {
        id: syncTimer

        interval: 250
        onTriggered: state.sync()
    }

    function respond(answer: string) {
        if (!state.waiting && Greetd.state !== GreetdState.ReadyToLaunch)
            return;
        state.failed = false;
        state.errorMessage = "";
        if (Greetd.state === GreetdState.ReadyToLaunch) {
            launch();
            return;
        }
        state.waiting = false;
        state.answered = true;
        state.chosen = true;
        state.pending = true;
        Greetd.respond(answer);
    }

    // The user is typing a new answer after a mistake
    function clearFailure() {
        state.failed = false;
        state.errorMessage = "";
    }

    function reset() {
        state.failed = false;
        state.errorMessage = "";
        state.message = "";
        state.prompt = "";
        state.waiting = false;
        state.answered = false;
    }

    function launch() {
        remember.setText(state.session.id);
        Greetd.launch(state.session.command, state.session.environment, true);
    }

    Connections {
        target: Greetd

        function onAuthMessage(message: string, error: bool, responseRequired: bool, echoResponse: bool) {
            // Quickshell answers by itself the messages that need no answer
            state.pending = !responseRequired;
            if (state.openName !== state.userName) {
                if (responseRequired)
                    state.sync();
                return;
            }
            if (error) {
                state.errorMessage = message;
            } else if (!responseRequired) {
                state.message = message;
            }
            if (responseRequired) {
                state.prompt = message;
                state.echo = echoResponse;
                state.waiting = true;
            }
        }

        function onAuthFailure(message: string) {
            // greetd ends the session, so the user starts over with a new one.
            // Quickshell cancels the old one by itself, and goes back to
            // Inactive before greetd has answered.
            const failedName = state.openName;
            state.openName = "";
            state.pending = false;
            syncTimer.restart();
            if (failedName !== state.userName)
                return;
            state.failed = true;
            state.errorMessage = message;
            state.waiting = false;
            state.answered = false;
        }

        function onReadyToLaunch() {
            state.pending = false;
            // A password-less account waits for the user to say it is them
            if (!state.stale() && state.answered)
                state.launch();
        }

        function onError(error: string) {
            state.pending = false;
            state.openName = "";
            state.failed = true;
            state.errorMessage = error;
            state.waiting = false;
        }
    }

    // The session of the last login, for the next time
    FileView {
        id: remember

        path: Quickshell.statePath("last-session")
        onLoaded: state.lastSession = text().trim()
        // The greeter may have nowhere to keep it, and then it forgets
        onLoadFailed: {}
        onSaveFailed: {}
    }
}
