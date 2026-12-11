# SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
# SPDX-License-Identifier: CC0-1.0

# Lists Fluo in display managers
configure_file(fluo.desktop.in "${CMAKE_CURRENT_BINARY_DIR}/fluo.desktop" @ONLY)
install(FILES "${CMAKE_CURRENT_BINARY_DIR}/fluo.desktop"
    DESTINATION "${CMAKE_INSTALL_DATADIR}/wayland-sessions"
)
