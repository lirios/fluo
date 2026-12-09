# SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
# SPDX-License-Identifier: CC0-1.0

find_package(Qt6 REQUIRED COMPONENTS Core DBus Qml Test)

qt_add_executable(tst_accounts tst_accounts.cpp)
set_target_properties(tst_accounts PROPERTIES AUTOMOC ON)
target_compile_definitions(tst_accounts PRIVATE FLUO_QML_DIR="${PROJECT_BINARY_DIR}/qml")
target_link_libraries(tst_accounts PRIVATE Qt6::Core Qt6::DBus Qt6::Qml Qt6::Test "${CRYPT_LIBRARY}")
add_dependencies(tst_accounts fluoaccountsserviceplugin)

# A private bus stands in for the system bus
add_test(NAME accounts COMMAND "${DBUS_RUN_SESSION_EXECUTABLE}" -- sh -c
    "DBUS_SYSTEM_BUS_ADDRESS=\"$DBUS_SESSION_BUS_ADDRESS\" exec \"$0\""
    "$<TARGET_FILE:tst_accounts>")

qt_add_executable(tst_computer tst_computer.cpp)
set_target_properties(tst_computer PROPERTIES AUTOMOC ON)
target_compile_definitions(tst_computer PRIVATE FLUO_QML_DIR="${PROJECT_BINARY_DIR}/qml")
target_link_libraries(tst_computer PRIVATE Qt6::Core Qt6::DBus Qt6::Qml Qt6::Test)
add_dependencies(tst_computer fluocomputerserviceplugin)

add_test(NAME computer COMMAND "${DBUS_RUN_SESSION_EXECUTABLE}" -- sh -c
    "DBUS_SYSTEM_BUS_ADDRESS=\"$DBUS_SESSION_BUS_ADDRESS\" exec \"$0\""
    "$<TARGET_FILE:tst_computer>")
