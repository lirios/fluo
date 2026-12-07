# SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
# SPDX-License-Identifier: CC0-1.0

find_package(Qt6 REQUIRED COMPONENTS ShaderTools)

set(shaders reveal.frag)

set(outputs "")
foreach(shader IN LISTS shaders)
    set(output "${CMAKE_CURRENT_BINARY_DIR}/${shader}.qsb")
    add_custom_command(
        OUTPUT "${output}"
        COMMAND Qt6::qsb --qt6 -o "${output}" "${CMAKE_CURRENT_SOURCE_DIR}/${shader}"
        DEPENDS "${CMAKE_CURRENT_SOURCE_DIR}/${shader}" Qt6::qsb
        COMMENT "Compiling shader ${shader}"
        VERBATIM
    )
    list(APPEND outputs "${output}")
endforeach()

add_custom_target(fluo-shaders ALL DEPENDS ${outputs})

install(FILES ${outputs} DESTINATION "${CMAKE_INSTALL_DATADIR}/fluo/shell/Shaders")
