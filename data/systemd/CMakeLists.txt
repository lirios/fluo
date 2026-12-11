# SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
# SPDX-License-Identifier: CC0-1.0

# The user manager also looks in /usr/local/lib/systemd/user
set(FLUO_SYSTEMD_USER_UNIT_DIR "${CMAKE_INSTALL_PREFIX}/lib/systemd/user"
    CACHE PATH "Directory for systemd user units")

install(FILES
    fluo-session.target
    fluo-session-shutdown.target
    DESTINATION "${FLUO_SYSTEMD_USER_UNIT_DIR}"
)
