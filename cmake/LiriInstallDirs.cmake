# SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
# SPDX-License-Identifier: MIT

include(GNUInstallDirs)

if(NOT DEFINED CMAKE_INSTALL_QMLDIR)
    set(CMAKE_INSTALL_QMLDIR "${CMAKE_INSTALL_FULL_LIBDIR}/qt6/qml" CACHE STRING "Install directory for QML modules")
endif()
