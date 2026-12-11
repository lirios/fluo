# SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
# SPDX-License-Identifier: CC0-1.0

#
# Fluo.Session
#

liri_add_qml_module(fluosessionplugin
    URI Fluo.Session
    SOURCES
        session.cpp session.h
    LIBRARIES
        Qt6::Core
        Qt6::DBus
        Qt6::Qml
)
