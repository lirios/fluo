# SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
# SPDX-License-Identifier: CC0-1.0

configure_file(io.liri.Fluo.Settings.desktop.in
    "${CMAKE_CURRENT_BINARY_DIR}/io.liri.Fluo.Settings.desktop" @ONLY
)
install(FILES "${CMAKE_CURRENT_BINARY_DIR}/io.liri.Fluo.Settings.desktop"
    DESTINATION "${CMAKE_INSTALL_DATADIR}/applications"
)

configure_file(io.liri.Fluo.Settings.service.in
    "${CMAKE_CURRENT_BINARY_DIR}/io.liri.Fluo.Settings.service" @ONLY
)
install(FILES "${CMAKE_CURRENT_BINARY_DIR}/io.liri.Fluo.Settings.service"
    DESTINATION "${CMAKE_INSTALL_DATADIR}/dbus-1/services"
)
