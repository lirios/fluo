# SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
# SPDX-License-Identifier: CC0-1.0

# Cargo builds the binaries: crates/CMakeLists.txt sets cargo_bin_dir
set(fluo_binaries
    "${cargo_bin_dir}/fluo-compositor"
    "${cargo_bin_dir}/fluo-session"
    "${cargo_bin_dir}/fluo-settings"
)
set(fluo_portal "${cargo_bin_dir}/xdg-desktop-portal-fluo")

install(PROGRAMS ${fluo_binaries} DESTINATION "${CMAKE_INSTALL_BINDIR}")
# Only D-Bus activation starts the portal
install(PROGRAMS ${fluo_portal} DESTINATION "${CMAKE_INSTALL_LIBEXECDIR}")
