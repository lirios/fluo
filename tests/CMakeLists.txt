# SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
# SPDX-License-Identifier: CC0-1.0

# The tests start a private bus of their own
find_program(DBUS_DAEMON_EXECUTABLE NAMES dbus-daemon REQUIRED)

# The tests are written in Rust: Cargo builds and runs them against the modules
# built here, so the project is built first
if(NOT LIRI_SUPERBUILD)
    set(cargo_locked --locked)
endif()

# fluo_add_qml_test(<name>) adds the test <name>.rs
function(fluo_add_qml_test name)
    add_test(NAME ${name} COMMAND "${CMAKE_COMMAND}" -E env
        "QMAKE=$<TARGET_FILE:Qt6::qmake>"
        "FLUO_QML_DIR=${PROJECT_BINARY_DIR}/qml"
        "${CARGO_EXECUTABLE}" test ${cargo_locked} --package fluo-qml-tests --test ${name}
        --target-dir "${PROJECT_BINARY_DIR}/cargo"
        --profile "$<IF:$<CONFIG:Release,RelWithDebInfo,MinSizeRel>,release,dev>"
    )
    set_tests_properties(${name} PROPERTIES WORKING_DIRECTORY "${PROJECT_SOURCE_DIR}")
endfunction()

fluo_add_qml_test(accounts)
fluo_add_qml_test(brightness)
fluo_add_qml_test(compositor)
fluo_add_qml_test(computer)
fluo_add_qml_test(session)
