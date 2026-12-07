# SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
# SPDX-License-Identifier: CC0-1.0

cmake_minimum_required(VERSION 3.25)
project(Fluo VERSION 0.1.0 LANGUAGES C CXX)

include(GNUInstallDirs)

foreach(path IN ITEMS CMAKE_INSTALL_PREFIX CMAKE_INSTALL_FULL_BINDIR CMAKE_INSTALL_FULL_LIBDIR CMAKE_INSTALL_FULL_DATADIR)
    string(REPLACE "'" "'\\''" "${path}_SH" "${${path}}")
endforeach()
configure_file(prefix.sh.in prefix.sh @ONLY NEWLINE_STYLE UNIX)

add_subdirectory(crates)
add_subdirectory(bin)
add_subdirectory(shell)
add_subdirectory(data/settings)
add_subdirectory(wallpapers)
