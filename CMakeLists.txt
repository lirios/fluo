# SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
# SPDX-License-Identifier: CC0-1.0

cmake_minimum_required(VERSION 3.25)

project(Fluo
    DESCRIPTION "Fluo desktop environment using Wayland"
    VERSION 0.1.0
    LANGUAGES C CXX
)

## Add some paths to check for CMake modules:
if(PROJECT_IS_TOP_LEVEL)
    list(APPEND CMAKE_MODULE_PATH
        "${CMAKE_CURRENT_LIST_DIR}/cmake-shared"
    )
endif()

# -- Options ------------------------------------------------------------------

## Build tests option:
option(FLUO_BUILD_TESTS "Build the QML module tests" ON)

# -- Prefix -------------------------------------------------------------------

## Configure installation paths for shell scripts:
if(PROJECT_IS_TOP_LEVEL)
    include(LiriPrefix)
endif()

# -- C++ ----------------------------------------------------------------------

## C++ standard and compiler settings:
include(LiriSetup)

## Treat warnings as errors:
add_compile_options(-Wall -Wextra -Werror)

# -- Qt -----------------------------------------------------------------------

## Find required packages: Qt6
find_package(Qt6 6.8 REQUIRED COMPONENTS Core Gui Qml)
qt_standard_project_setup(REQUIRES 6.8)

## Enable Qt features:
set(CMAKE_AUTOMOC ON)
set(CMAKE_AUTOMOC_PATH_PREFIX ON)

# -- Includes -----------------------------------------------------------------

include(CTest)

# -- Subdirectories -----------------------------------------------------------

add_subdirectory(crates)
add_subdirectory(bin)
add_subdirectory(shell)
add_subdirectory(data/settings)
add_subdirectory(data/applications)
add_subdirectory(data/systemd)
add_subdirectory(data/portal)
add_subdirectory(data/wayland-sessions)
add_subdirectory(wallpapers)
if(FLUO_BUILD_TESTS)
    enable_testing()
    add_subdirectory(tests)
endif()
