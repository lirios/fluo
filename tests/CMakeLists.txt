# SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
# SPDX-License-Identifier: CC0-1.0

find_program(DBUS_RUN_SESSION_EXECUTABLE NAMES dbus-run-session REQUIRED)

add_subdirectory(services)
add_subdirectory(session)
