# OpenArc's Ladybird engine on Windows (docs/ladybird-engine.md): `openarc-ladybird.exe`, the Linux host
# (linux/host_main.cpp) with Win32 windows in place of X11 ones (win32_surface.cpp), each page a child window of the
# shell's page holder. Included from UI/OpenArc/CMakeLists.txt; laid out as Ladybird builds on Windows: the host, its
# helpers and every DLL in bin/, resources in share/Lagom.

add_executable(openarc_ladybird_host
    linux/host_main.cpp
    linux/host_keys.cpp
    windows/win32_surface.cpp
    # Declares Windows 10 and 11, without which a child window cannot be layered.
    windows/openarc-ladybird.manifest
)

target_include_directories(openarc_ladybird_host PRIVATE
    "${CMAKE_CURRENT_SOURCE_DIR}/linux"
    "${CMAKE_CURRENT_SOURCE_DIR}/windows"
    "${CMAKE_CURRENT_BINARY_DIR}/.."
    "${LADYBIRD_SOURCE_DIR}"
    "${LADYBIRD_SOURCE_DIR}/Services"
)
target_compile_features(openarc_ladybird_host PRIVATE cxx_std_23)
target_compile_definitions(openarc_ladybird_host PRIVATE
    OPENARC_LADYBIRD_VERSION="${OPENARC_LADYBIRD_BROWSER_VERSION}"
    OPENARC_LADYBIRD_COMMIT="${OPENARC_LADYBIRD_COMMIT}"
)
target_link_libraries(openarc_ladybird_host PRIVATE
    AK LibCore LibFileSystem LibGfx LibIPC LibMain LibThreading LibURL LibUnicode LibWebCommon LibWebView
    OpenSSL::Crypto OpenSSL::SSL
    user32 gdi32 shell32 ws2_32 imm32 ole32
)
set_target_properties(openarc_ladybird_host PROPERTIES OUTPUT_NAME "openarc-ladybird")
# No console window of its own; the shell keeps what it prints in a log.
ladybird_windows_bin(openarc_ladybird_host)

# Ladybird's helpers beside it in bin/, as Ladybird builds them on Windows; the host plays the part of the Hub,
# which stays out.
set(OPENARC_LADYBIRD_HELPERS ${ladybird_helper_processes})
list(REMOVE_ITEM OPENARC_LADYBIRD_HELPERS Hub)
add_dependencies(openarc_ladybird_host ${OPENARC_LADYBIRD_HELPERS})

copy_resources_to_build("${CMAKE_BINARY_DIR}/share/Lagom" openarc_ladybird_host)
add_dependencies(openarc_ladybird_host openarc_ladybird_host_build_resource_files)

# What package needs to know: the helpers' executables.
set(helper_list "")
foreach (helper IN LISTS OPENARC_LADYBIRD_HELPERS)
    get_target_property(helper_executable ${helper} OUTPUT_NAME)
    if (NOT helper_executable)
        set(helper_executable ${helper})
    endif()
    string(APPEND helper_list "${helper_executable}\n")
endforeach()
file(WRITE "${CMAKE_BINARY_DIR}/openarc-ladybird-helpers.txt" "${helper_list}")
