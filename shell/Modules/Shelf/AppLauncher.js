// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

// Pure helpers for the application launcher. A pragma library cannot reach
// the Quickshell singleton, so process execution stays in QML: use
// buildCommand() and pass the result to Quickshell.execDetached().

.pragma library

// Applications that should be listed in the launcher, sorted by name.
// An optional query filters on name, generic name and comment.
function listEntries(entries, query) {
    const needle = (query || "").trim().toLowerCase();

    return entries
        .filter(e => !e.noDisplay)
        .filter(e => needle === "" || matches(e, needle))
        .sort((a, b) => a.name.localeCompare(b.name));
}

function matches(entry, needle) {
    return [entry.name, entry.genericName, entry.comment]
        .some(s => s && s.toLowerCase().includes(needle));
}

// Builds the argv to launch a desktop entry, or null if it has no command.
// WAYLAND_SOCKET is unset so that the child doesn't inherit the shell's
// socket and instead connects to the compositor on its own.
function buildCommand(entry) {
    if (!entry || !entry.command || entry.command.length === 0)
        return null;

    const argv = ["env", "-u", "WAYLAND_SOCKET"];
    if (entry.workingDirectory)
        argv.push("-C", entry.workingDirectory);
    argv.push("--");

    return argv.concat(Array.from(entry.command));
}
