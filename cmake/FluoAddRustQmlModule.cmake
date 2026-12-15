# SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
# SPDX-License-Identifier: MIT

# fluo_add_rust_qml_module(<target> URI <uri> ARCHIVE_DIR <dir> EXPORT_DIR <dir>
#                          [LIBRARIES <library>...])
#
# Assembles a QML module written in Rust with cxx-qt. Cargo builds the crate,
# which declares a dynamic QML module, as a static library named after the plugin (the URI with underscores,
# such as Fluo_Services_Brightness) in ARCHIVE_DIR, and exports the qmldir and
# the qmltypes under EXPORT_DIR/qml_modules. This links the plugin from the
# static library, because a Rust cdylib hides the two symbols Qt looks for, then
# builds the module into <build>/qml and installs it to CMAKE_INSTALL_QMLDIR.
# LIBRARIES are the system libraries that the crate uses.
#
# The files that Cargo writes are collected in the global properties
# FLUO_RUST_QML_FILES, so that the target that runs Cargo can list them as
# byproducts, and the module is built after the target fluo-rust.
function(fluo_add_rust_qml_module target)
    cmake_parse_arguments(PARSE_ARGV 1 arg "" "URI;ARCHIVE_DIR;EXPORT_DIR" "LIBRARIES")
    string(REPLACE "." "/" module_path "${arg_URI}")
    string(REPLACE "." "_" plugin "${arg_URI}")
    set(output_dir "${PROJECT_BINARY_DIR}/qml/${module_path}")
    set(archive "${arg_ARCHIVE_DIR}/lib${plugin}.a")
    set(exported_dir "${arg_EXPORT_DIR}/qml_modules/${module_path}")

    # Only the plugin entry points are visible, not everything in the archive
    set(version_script "${CMAKE_CURRENT_BINARY_DIR}/${target}.map")
    file(WRITE "${version_script}"
        "{ global: qt_plugin_instance; qt_plugin_query_metadata_v2; local: *; };\n")
    # CMake wants a source to link a library
    set(source "${CMAKE_CURRENT_BINARY_DIR}/${target}.cpp")
    file(WRITE "${source}" "// The code is in ${archive}\n")

    add_library(${target} MODULE "${source}")
    set_target_properties(${target} PROPERTIES
        OUTPUT_NAME ${plugin}
        AUTOMOC OFF
        AUTOUIC OFF
        AUTORCC OFF
        LIBRARY_OUTPUT_DIRECTORY "${output_dir}"
        LINK_DEPENDS "${version_script};${archive}"
    )
    target_link_options(${target} PRIVATE "LINKER:--version-script=${version_script}")
    find_package(Threads REQUIRED)
    target_link_libraries(${target} PRIVATE
        # Cargo bundled the C++ side of cxx-qt into the archive, which nothing
        # else references
        "$<LINK_LIBRARY:WHOLE_ARCHIVE,${archive}>"
        Qt6::Core
        # Cargo builds one cxx-qt-lib for the whole workspace, with the Gui
        # types that fluo-settings uses
        Qt6::Gui
        Qt6::Qml
        Threads::Threads
        ${CMAKE_DL_LIBS}
        m
        ${arg_LIBRARIES}
    )
    add_dependencies(${target} fluo-rust)

    add_custom_command(TARGET ${target} POST_BUILD
        COMMAND "${CMAKE_COMMAND}" -E copy_if_different
            "${exported_dir}/qmldir" "${exported_dir}/plugin.qmltypes" "${output_dir}"
        VERBATIM
    )

    install(TARGETS ${target} LIBRARY DESTINATION "${CMAKE_INSTALL_QMLDIR}/${module_path}")
    install(FILES "${exported_dir}/qmldir" "${exported_dir}/plugin.qmltypes"
        DESTINATION "${CMAKE_INSTALL_QMLDIR}/${module_path}")

    set_property(GLOBAL APPEND PROPERTY FLUO_RUST_QML_FILES
        "${archive}" "${exported_dir}/qmldir" "${exported_dir}/plugin.qmltypes")
endfunction()
