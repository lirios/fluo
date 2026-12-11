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
