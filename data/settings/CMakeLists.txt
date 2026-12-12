# SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
# SPDX-License-Identifier: CC0-1.0

# Settei looks for settei-schemas.compiled in <datadir>/settei/schemas,
# so install the schemas there and compile them at install time.
set(_settei_schema_dir "${CMAKE_INSTALL_DATADIR}/settei/schemas")

install(DIRECTORY "${CMAKE_CURRENT_SOURCE_DIR}/"
    DESTINATION "${_settei_schema_dir}"
    PATTERN ".*" EXCLUDE
    PATTERN "CMakeLists.txt" EXCLUDE
    PATTERN "README.md" EXCLUDE
)

install(CODE "
    set(_prefix \"\$ENV{DESTDIR}\${CMAKE_INSTALL_PREFIX}\")
    set(_compiler \"\${_prefix}/${CMAKE_INSTALL_BINDIR}/settei-compile-schemas\")
    if(NOT EXISTS \"\${_compiler}\")
        # A separate variable: find_program() skips one that is already set.
        find_program(_system_compiler settei-compile-schemas)
        set(_compiler \"\${_system_compiler}\")
    endif()
    if(_compiler)
        execute_process(COMMAND \"\${_compiler}\" --targetdir \"\${_prefix}/${_settei_schema_dir}\" \"\${_prefix}/${_settei_schema_dir}\"
            RESULT_VARIABLE _res)
        if(NOT _res EQUAL 0)
            message(WARNING \"settei-compile-schemas failed (\${_res})\")
        endif()
    else()
        message(WARNING \"settei-compile-schemas not found; schemas not compiled\")
    endif()
")
