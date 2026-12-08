// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

// Pure helpers to track running applications from the app id of their
// toplevels. A task is an application: every toplevel with the same
// application key belongs to it, whether or not it has a desktop entry.
// A pragma library cannot reach the Quickshell singletons, so the callers
// pass in the desktop entries and the heuristic lookup.

.pragma library

// App ids and desktop entry ids are compared case-insensitively.
function normalize(id) {
    return (id || "").toLowerCase();
}

// Desktop entry with the given id, if any.
function entryOf(id, applications) {
    const needle = normalize(id);
    return applications.find(e => normalize(e.id) === needle) ?? null;
}

// Desktop entry of an app id: an id match wins over the heuristic lookup.
function findEntry(appId, applications, heuristicLookup) {
    if (normalize(appId) === "")
        return null;

    return entryOf(appId, applications) ?? heuristicLookup(appId) ?? null;
}

// Identifies the application an app id belongs to: the id of its desktop
// entry, or the app id itself when there is none. Empty for toplevels
// that have not set an app id.
function applicationKey(appId, applications, heuristicLookup) {
    const entry = findEntry(appId, applications, heuristicLookup);
    return normalize(entry ? entry.id : appId);
}

// Desktop entry of an application. Running applications resolve it from
// their toplevels exactly as applicationKey() does, which also finds entries
// that are missing from the applications list (e.g. NoDisplay ones); an
// application that is not running can only be a pinned entry, found by id.
function entryOfApplication(key, appToplevels, applications, heuristicLookup) {
    for (const toplevel of appToplevels) {
        const entry = findEntry(toplevel.appId, applications, heuristicLookup);
        if (entry)
            return entry;
    }

    return entryOf(key, applications);
}

// Application keys to show, in display order: pinned desktop entries first,
// then the other running applications in toplevel order. pinnedIds is
// undefined when the settings schema is not installed.
function listApplications(pinnedIds, toplevels, applications, heuristicLookup) {
    const keys = [];
    const add = key => {
        if (key !== "" && !keys.includes(key))
            keys.push(key);
    };

    for (const id of pinnedIds ?? []) {
        const entry = entryOf(id, applications);
        if (entry)
            add(normalize(entry.id));
    }
    for (const toplevel of toplevels)
        add(applicationKey(toplevel.appId, applications, heuristicLookup));

    return keys;
}

// Toplevels that belong to an application.
function toplevelsOf(key, toplevels, applications, heuristicLookup) {
    return toplevels.filter(t => applicationKey(t.appId, applications, heuristicLookup) === key);
}

// Toplevels of every running application, by application key.
function groupByApplication(toplevels, applications, heuristicLookup) {
    const groups = Object.create(null);

    for (const toplevel of toplevels) {
        const key = applicationKey(toplevel.appId, applications, heuristicLookup);
        if (key !== "")
            groups[key] = (groups[key] ?? []).concat([toplevel]);
    }

    return groups;
}

// What a click on a running application does: its only window is toggled,
// several windows are cycled through.
function clickAction(appToplevels) {
    const current = appToplevels.findIndex(t => t.activated && !t.minimized);

    if (current < 0) {
        const toplevel = appToplevels.find(t => !t.minimized) ?? appToplevels[0];
        return { toplevel, minimize: false };
    }

    const next = (current + 1) % appToplevels.length;
    return { toplevel: appToplevels[next], minimize: next === current };
}

// Window to focus when an application is opened again, e.g. from the
// launcher. Unlike clickAction() it never minimizes or cycles.
function focusTarget(appToplevels) {
    return appToplevels.find(t => t.activated && !t.minimized) ?? clickAction(appToplevels).toplevel;
}
