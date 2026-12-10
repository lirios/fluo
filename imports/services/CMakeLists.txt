# SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
# SPDX-License-Identifier: CC0-1.0

#
# Fluo.Services.AccountsService
#

find_library(CRYPT_LIBRARY NAMES crypt REQUIRED)

liri_add_qml_module(fluoaccountsserviceplugin
    URI Fluo.Services.AccountsService
    SOURCES
        accounts/accounts.cpp accounts/accounts.h
        accounts/accountsdbus.cpp accounts/accountsdbus.h
        accounts/useraccount.cpp accounts/useraccount.h
        accounts/usersmodel.cpp accounts/usersmodel.h
        accounts/valuetypes.h
    LIBRARIES
        Qt6::Core
        Qt6::DBus
        Qt6::Qml
        "${CRYPT_LIBRARY}"
)

# The generated type registration includes headers by file name
target_include_directories(fluoaccountsserviceplugin PRIVATE accounts)

#
# Fluo.Services.Computer
#

liri_add_qml_module(fluocomputerserviceplugin
    URI Fluo.Services.Computer
    SOURCES
        computer/computer.cpp computer/computer.h
        computer/login1backend.cpp computer/login1backend.h
        computer/powertypes.h
        computer/upowerbackend.cpp computer/upowerbackend.h
    LIBRARIES
        Qt6::Core
        Qt6::DBus
        Qt6::Qml
)

target_include_directories(fluocomputerserviceplugin PRIVATE computer)

#
# Fluo.Services.Brightness
#

liri_add_qml_module(fluobrightnessserviceplugin
    URI Fluo.Services.Brightness
    SOURCES
        brightness/brightness.cpp brightness/brightness.h
    LIBRARIES
        Qt6::Core
        Qt6::DBus
        Qt6::Qml
)

target_include_directories(fluobrightnessserviceplugin PRIVATE brightness)
