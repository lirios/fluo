# SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
# SPDX-License-Identifier: CC0-1.0

# xdg-desktop-portal reads .portal files only from its own data directory,
# or from $XDG_DESKTOP_PORTAL_DIR: see docs/architecture/portal.md
install(FILES fluo.portal
    DESTINATION "${CMAKE_INSTALL_DATADIR}/xdg-desktop-portal/portals"
)
install(FILES fluo-portals.conf
    DESTINATION "${CMAKE_INSTALL_DATADIR}/xdg-desktop-portal"
)

configure_file(org.freedesktop.impl.portal.desktop.fluo.service.in
    "${CMAKE_CURRENT_BINARY_DIR}/org.freedesktop.impl.portal.desktop.fluo.service" @ONLY
)
install(FILES "${CMAKE_CURRENT_BINARY_DIR}/org.freedesktop.impl.portal.desktop.fluo.service"
    DESTINATION "${CMAKE_INSTALL_DATADIR}/dbus-1/services"
)

configure_file(xdg-desktop-portal-fluo.service.in
    "${CMAKE_CURRENT_BINARY_DIR}/xdg-desktop-portal-fluo.service" @ONLY
)
install(FILES "${CMAKE_CURRENT_BINARY_DIR}/xdg-desktop-portal-fluo.service"
    DESTINATION "${FLUO_SYSTEMD_USER_UNIT_DIR}"
)
