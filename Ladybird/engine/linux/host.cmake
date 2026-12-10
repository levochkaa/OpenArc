# OpenArc's Ladybird engine on Linux (docs/ladybird-engine.md): `openarc-ladybird`, a process beside the GPUI shell
# that runs Ladybird's application and shows each page in an X11 window inside the shell's page holder. Included from
# UI/OpenArc/CMakeLists.txt; laid out as Ladybird installs on Linux: bin/ (the host), libexec/ (Ladybird's helpers),
# lib/ and share/Lagom (resources).

include(GNUInstallDirs)
find_package(PkgConfig REQUIRED)
pkg_check_modules(OPENARC_X11 REQUIRED IMPORTED_TARGET x11 xkbcommon)

add_executable(openarc_ladybird_host
    linux/host_main.cpp
    linux/host_keys.cpp
    linux/x11_surface.cpp
)

target_include_directories(openarc_ladybird_host PRIVATE
    "${CMAKE_CURRENT_SOURCE_DIR}/linux"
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
    PkgConfig::OPENARC_X11
)

set(OPENARC_LADYBIRD_STAGE "${CMAKE_BINARY_DIR}/${IN_BUILD_PREFIX}")
set_target_properties(openarc_ladybird_host PROPERTIES
    OUTPUT_NAME "openarc-ladybird"
    RUNTIME_OUTPUT_DIRECTORY "${OPENARC_LADYBIRD_STAGE}${CMAKE_INSTALL_BINDIR}"
)

# Ladybird's helpers beside it, as its own install puts them; the host plays the part of the Hub, which stays out.
set(OPENARC_LADYBIRD_HELPERS ${ladybird_helper_processes})
list(REMOVE_ITEM OPENARC_LADYBIRD_HELPERS Hub)
set_target_properties(${OPENARC_LADYBIRD_HELPERS} PROPERTIES
    RUNTIME_OUTPUT_DIRECTORY "${OPENARC_LADYBIRD_STAGE}${CMAKE_INSTALL_LIBEXECDIR}"
)
add_dependencies(openarc_ladybird_host ${OPENARC_LADYBIRD_HELPERS})

copy_resources_to_build("${OPENARC_LADYBIRD_STAGE}${CMAKE_INSTALL_DATADIR}/Lagom" openarc_ladybird_host)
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
