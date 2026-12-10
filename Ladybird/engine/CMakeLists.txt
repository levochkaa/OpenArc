# OpenArc's Ladybird engine: Ladybird's libraries with OpenArc's layer, as the framework "OpenArc Ladybird"
# (docs/ladybird-engine.md). Ladybird/engine/apply.sh puts this file in UI/OpenArc of a Ladybird checkout, where it
# takes the place of Ladybird's own Qt UI (patches/openarc-subdirectory.patch).

# The web view of Ladybird's AppKit port, which Ladybird dropped for Qt; the layer carries it (appkit/).
set(OPENARC_APPKIT_DIR "${CMAKE_CURRENT_SOURCE_DIR}/appkit")

execute_process(
    COMMAND git -C "${LADYBIRD_SOURCE_DIR}" rev-parse --short=10 HEAD
    OUTPUT_VARIABLE OPENARC_LADYBIRD_COMMIT
    OUTPUT_STRIP_TRAILING_WHITESPACE
    ERROR_QUIET
)
if (NOT OPENARC_LADYBIRD_COMMIT)
    set(OPENARC_LADYBIRD_COMMIT "unknown")
endif()

if (NOT LADYBIRD_BROWSER_VERSION)
    set(OPENARC_LADYBIRD_BROWSER_VERSION "1.0")
else()
    set(OPENARC_LADYBIRD_BROWSER_VERSION "${LADYBIRD_BROWSER_VERSION}")
endif()

if (WIN32)
    # Windows: the same host process as Linux's, with Win32 windows in place of X11 ones (windows/).
    include("${CMAKE_CURRENT_SOURCE_DIR}/windows/host.cmake")
    return()
endif()

if (NOT APPLE)
    # Linux: a host process beside the GPUI shell instead of a framework in its process (linux/).
    include("${CMAKE_CURRENT_SOURCE_DIR}/linux/host.cmake")
    return()
endif()

add_library(openarc_ladybird SHARED
    openarc/engine_main.mm
    openarc/ladybird_page.mm
    # The web view and its pieces from Ladybird's AppKit port.
    ${OPENARC_APPKIT_DIR}/Application/ClipboardTypes.mm
    ${OPENARC_APPKIT_DIR}/Application/EventLoopImplementationMacOS.mm
    ${OPENARC_APPKIT_DIR}/Interface/Event.mm
    ${OPENARC_APPKIT_DIR}/Interface/LadybirdWebView.mm
    ${OPENARC_APPKIT_DIR}/Interface/LadybirdWebViewBridge.cpp
    ${OPENARC_APPKIT_DIR}/Interface/Palette.mm
    ${OPENARC_APPKIT_DIR}/Interface/SelectDropdown.mm
    ${OPENARC_APPKIT_DIR}/Utilities/Conversions.mm
    ${OPENARC_APPKIT_DIR}/Utilities/DictionaryLookup.mm
    ${OPENARC_APPKIT_DIR}/Utilities/ExternalURLHandler.mm
)

target_include_directories(openarc_ladybird PRIVATE
    "${CMAKE_CURRENT_SOURCE_DIR}"
    "${OPENARC_APPKIT_DIR}"
    "${CMAKE_CURRENT_BINARY_DIR}/.."
    "${LADYBIRD_SOURCE_DIR}"
    "${LADYBIRD_SOURCE_DIR}/Services"
)

target_compile_options(openarc_ladybird PRIVATE
    $<$<COMPILE_LANGUAGE:CXX>:-fobjc-arc>
    $<$<COMPILE_LANGUAGE:CXX>:-Wno-deprecated-anon-enum-enum-conversion>
)
target_compile_features(openarc_ladybird PRIVATE cxx_std_23)
target_compile_definitions(openarc_ladybird PRIVATE
    OPENARC_LADYBIRD_VERSION="${OPENARC_LADYBIRD_BROWSER_VERSION}"
    OPENARC_LADYBIRD_COMMIT="${OPENARC_LADYBIRD_COMMIT}"
)

target_link_libraries(openarc_ladybird PRIVATE
    AK LibCore LibFileSystem LibGamepad LibGfx LibHTTP LibIPC LibMain LibThreading LibURL LibUnicode LibWakeLock
    LibWebCommon LibWebView
    OpenSSL::Crypto OpenSSL::SSL
    "-framework Cocoa -framework Metal -framework QuartzCore -framework UniformTypeIdentifiers -framework ImageIO -framework UserNotifications"
)

# The framework's binary: OpenArc loads it with dlopen and finds Ladybird's libraries beside it.
set_target_properties(openarc_ladybird PROPERTIES
    OUTPUT_NAME "OpenArc Ladybird"
    PREFIX ""
    SUFFIX ""
    INSTALL_NAME_DIR "@rpath/OpenArc Ladybird.framework/Versions/A"
    BUILD_WITH_INSTALL_NAME_DIR TRUE
    BUILD_RPATH "@loader_path/Libraries"
    INSTALL_RPATH "@loader_path/Libraries"
)

# The helpers the framework carries come from the same build, laid out as in the framework: Helpers/ beside
# Resources/, where the helpers look for Ladybird's fonts, themes and pages. The layer plays the part of Ladybird's Hub
# in OpenArc's own process, so Hub stays out.
set(OPENARC_LADYBIRD_HELPERS ${ladybird_helper_processes})
list(REMOVE_ITEM OPENARC_LADYBIRD_HELPERS Hub)
set(OPENARC_LADYBIRD_STAGE "${CMAKE_BINARY_DIR}/openarc-ladybird")
set_target_properties(${OPENARC_LADYBIRD_HELPERS} PROPERTIES RUNTIME_OUTPUT_DIRECTORY "${OPENARC_LADYBIRD_STAGE}/Helpers")
add_dependencies(openarc_ladybird ${OPENARC_LADYBIRD_HELPERS})
# Ladybird puts its resources in an app bundle on macOS; a framework's library is no bundle, so they are copied as on
# the other platforms.
set(openarc_ladybird_apple "${APPLE}")
set(APPLE FALSE)
copy_resources_to_build("${OPENARC_LADYBIRD_STAGE}/Resources" openarc_ladybird)
set(APPLE "${openarc_ladybird_apple}")
add_dependencies(openarc_ladybird openarc_ladybird_build_resource_files)

# What package needs to know about the helpers: their executables (ladybird-render for WebContent, and so on), and the
# entitlements each one is signed with, which Ladybird names after the executable.
set(helper_list "")
foreach (helper IN LISTS OPENARC_LADYBIRD_HELPERS)
    get_target_property(helper_binary_dir ${helper} BINARY_DIR)
    get_target_property(helper_executable ${helper} OUTPUT_NAME)
    if (NOT helper_executable)
        set(helper_executable ${helper})
    endif()
    string(APPEND helper_list "${helper_executable}\t${helper_binary_dir}/${helper_executable}.release.entitlements\n")
endforeach()
file(WRITE "${OPENARC_LADYBIRD_STAGE}/helpers.tsv" "${helper_list}")
