# SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
# SPDX-License-Identifier: CC0-1.0

find_program(CARGO_EXECUTABLE NAMES cargo REQUIRED)

set(cargo_target_dir "${PROJECT_BINARY_DIR}/cargo")
set(optimized "$<CONFIG:Release,RelWithDebInfo,MinSizeRel>")
set(cargo_profile "$<IF:${optimized},release,dev>")
set(cargo_bin_dir "${cargo_target_dir}/$<IF:${optimized},release,debug>")

# Cargo handles incremental builds for the Rust workspace.
add_custom_target(fluo-rust ALL
    COMMAND "${CARGO_EXECUTABLE}" build --locked --workspace
        --target-dir "${cargo_target_dir}"
        --profile "${cargo_profile}"
    WORKING_DIRECTORY "${PROJECT_SOURCE_DIR}"
    USES_TERMINAL
    VERBATIM
)

# For bin/CMakeLists.txt, which installs the binaries
set(cargo_bin_dir "${cargo_bin_dir}" PARENT_SCOPE)
