# SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
# SPDX-License-Identifier: CC0-1.0

find_package(Qt6 REQUIRED COMPONENTS Core DBus Qml Test)

qt_add_executable(tst_session tst_session.cpp)
set_target_properties(tst_session PROPERTIES AUTOMOC ON)
target_compile_definitions(tst_session PRIVATE FLUO_QML_DIR="${PROJECT_BINARY_DIR}/qml")
target_link_libraries(tst_session PRIVATE Qt6::Core Qt6::DBus Qt6::Qml Qt6::Test)
add_dependencies(tst_session fluosessionplugin)

# A private bus stands in for both the session and the system bus
add_test(NAME session COMMAND "${DBUS_RUN_SESSION_EXECUTABLE}" -- sh -c
    "DBUS_SYSTEM_BUS_ADDRESS=\"$DBUS_SESSION_BUS_ADDRESS\" exec \"$0\""
    "$<TARGET_FILE:tst_session>")
