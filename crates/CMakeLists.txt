# SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
# SPDX-License-Identifier: CC0-1.0

find_program(CARGO_EXECUTABLE NAMES cargo REQUIRED)

set(cargo_target_dir "${PROJECT_BINARY_DIR}/cargo")
set(optimized "$<CONFIG:Release,RelWithDebInfo,MinSizeRel>")
set(cargo_profile "$<IF:${optimized},release,dev>")
set(cargo_bin_dir "${cargo_target_dir}/$<IF:${optimized},release,debug>")

# QML modules written in Rust. Cargo writes their files, which the target below
# lists as byproducts.
include(${PROJECT_SOURCE_DIR}/cmake/FluoAddRustQmlModule.cmake)
# Hashes the passwords that fluo-accounts sends
find_library(CRYPT_LIBRARY NAMES crypt REQUIRED)
fluo_add_rust_qml_module(fluoaccountsserviceplugin
    URI Fluo.Services.AccountsService
    ARCHIVE_DIR "${cargo_bin_dir}"
    EXPORT_DIR "${cargo_target_dir}/cxxqt"
    LIBRARIES "${CRYPT_LIBRARY}"
)
fluo_add_rust_qml_module(fluobrightnessserviceplugin
    URI Fluo.Services.Brightness
    ARCHIVE_DIR "${cargo_bin_dir}"
    EXPORT_DIR "${cargo_target_dir}/cxxqt"
)
fluo_add_rust_qml_module(fluopolkitserviceplugin
    URI Fluo.Services.Polkit
    ARCHIVE_DIR "${cargo_bin_dir}"
    EXPORT_DIR "${cargo_target_dir}/cxxqt"
)
fluo_add_rust_qml_module(fluocompositorplugin
    URI Fluo.Compositor
    ARCHIVE_DIR "${cargo_bin_dir}"
    EXPORT_DIR "${cargo_target_dir}/cxxqt"
)
fluo_add_rust_qml_module(fluocomputerserviceplugin
    URI Fluo.Services.Computer
    ARCHIVE_DIR "${cargo_bin_dir}"
    EXPORT_DIR "${cargo_target_dir}/cxxqt"
)
fluo_add_rust_qml_module(fluodialogsplugin
    URI Fluo.Dialogs
    ARCHIVE_DIR "${cargo_bin_dir}"
    EXPORT_DIR "${cargo_target_dir}/cxxqt"
)
fluo_add_rust_qml_module(fluosessionplugin
    URI Fluo.Session
    ARCHIVE_DIR "${cargo_bin_dir}"
    EXPORT_DIR "${cargo_target_dir}/cxxqt"
)
get_property(fluo_rust_qml_files GLOBAL PROPERTY FLUO_RUST_QML_FILES)

# The superbuild points Cargo at its own checkouts of Liri crates, which
# changes Cargo.lock, so only a standalone build can insist on the lock file.
if(LIRI_SUPERBUILD)
    set(cargo_locked "")
else()
    set(cargo_locked --locked)
endif()

# Cargo handles incremental builds for the Rust workspace.
add_custom_target(fluo-rust ALL
    # cxx-qt finds Qt through qmake. The shell only takes calls for dialogs
    # from the portal where bin/ installs it, and fluo-settings looks for QML
    # modules where they are installed.
    COMMAND "${CMAKE_COMMAND}" -E env "QMAKE=$<TARGET_FILE:Qt6::qmake>"
        "FLUO_PORTAL_PATH=${CMAKE_INSTALL_FULL_LIBEXECDIR}/xdg-desktop-portal-fluo"
        "FLUO_INSTALL_QMLDIR=${CMAKE_INSTALL_FULL_QMLDIR}"
        "${CARGO_EXECUTABLE}" build ${cargo_locked} --workspace
        --target-dir "${cargo_target_dir}"
        --profile "${cargo_profile}"
    WORKING_DIRECTORY "${PROJECT_SOURCE_DIR}"
    BYPRODUCTS ${fluo_rust_qml_files}
    USES_TERMINAL
    VERBATIM
)

# For bin/CMakeLists.txt, which installs the binaries
set(cargo_bin_dir "${cargo_bin_dir}" PARENT_SCOPE)
