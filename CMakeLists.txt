# SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
# SPDX-License-Identifier: CC0-1.0

cmake_minimum_required(VERSION 3.25)

project(Fluo
    DESCRIPTION "Fluo desktop environment using Wayland"
    VERSION 0.1.0
    LANGUAGES C CXX
)

# -- Options ------------------------------------------------------------------

## Build tests option:
option(FLUO_BUILD_TESTS "Build the QML module tests" ON)

# -- C++ ----------------------------------------------------------------------

## Enable C++23:
set(CMAKE_CXX_STANDARD 23)
set(CMAKE_CXX_STANDARD_REQUIRED ON)

## Position independent code:
set(CMAKE_POSITION_INDEPENDENT_CODE ON)

# -- Qt -----------------------------------------------------------------------

find_package(Qt6 6.8 REQUIRED COMPONENTS Core DBus Qml)
qt_standard_project_setup(REQUIRES 6.8)

# -- Includes -----------------------------------------------------------------

include(CTest)
include(cmake/LiriAddQmlModule.cmake)
include(cmake/LiriInstallDirs.cmake)

# -- Paths --------------------------------------------------------------------

foreach(path IN ITEMS CMAKE_INSTALL_PREFIX CMAKE_INSTALL_FULL_BINDIR CMAKE_INSTALL_FULL_LIBDIR CMAKE_INSTALL_FULL_DATADIR)
    string(REPLACE "'" "'\\''" "${path}_SH" "${${path}}")
endforeach()
configure_file(prefix.sh.in prefix.sh @ONLY NEWLINE_STYLE UNIX)

# -- Subdirectories -----------------------------------------------------------

add_subdirectory(crates)
add_subdirectory(bin)
add_subdirectory(imports/services)
add_subdirectory(shell)
add_subdirectory(data/settings)
add_subdirectory(wallpapers)
if(FLUO_BUILD_TESTS)
    enable_testing()
    add_subdirectory(tests)
endif()
