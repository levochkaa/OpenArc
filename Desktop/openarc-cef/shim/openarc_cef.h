// The C interface the GPUI shell's Rust code calls to run CEF pages (docs/gpui-shell.md).
//
// Every function runs on CEF's UI thread, which is the thread that calls oa_cef_initialize and runs
// the message loop. CEF calls the callbacks on that thread too, from inside the message loop.

#ifndef OPENARC_DESKTOP_OPENARC_CEF_H_
#define OPENARC_DESKTOP_OPENARC_CEF_H_

#include <stdbool.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/// A page this layer created, numbered from 1. 0 is no page.
typedef uint64_t oa_page_id;

typedef enum oa_page_command {
  OA_PAGE_BACK = 0,
  OA_PAGE_FORWARD = 1,
  OA_PAGE_RELOAD = 2,
  OA_PAGE_STOP = 3,
} oa_page_command;

/// What a page reports. Strings are UTF-8 and live only for the call.
typedef struct oa_cef_callbacks {
  void* context;
  void (*page_created)(void* context, oa_page_id page);
  void (*address_changed)(void* context, oa_page_id page, const char* url);
  void (*title_changed)(void* context, oa_page_id page, const char* title);
  void (*favicon_changed)(void* context, oa_page_id page, const char* url);
  void (*loading_changed)(void* context,
                          oa_page_id page,
                          bool loading,
                          bool can_go_back,
                          bool can_go_forward);
  /// A link or script asked for a new tab or window; the page itself opens nothing.
  void (*open_requested)(void* context, oa_page_id opener, const char* url, bool foreground);
  /// The page took keyboard focus, as when it is clicked.
  void (*page_focused)(void* context, oa_page_id page);
  void (*page_closed)(void* context, oa_page_id page);
  /// Every page closed after oa_cef_quit; the message loop then returns.
  void (*all_pages_closed)(void* context);
} oa_cef_callbacks;

typedef struct oa_cef_settings {
  /// macOS: Chromium Embedded Framework.framework and the app bundle that holds the helpers.
  const char* framework_dir_path;
  const char* main_bundle_path;
  /// Windows and Linux: the executable that runs CEF's other processes; empty for this one.
  const char* browser_subprocess_path;
  const char* root_cache_path;
  const char* cache_path;
  /// The interface language, such as "en-US"; empty for the system's.
  const char* locale;
} oa_cef_settings;

/// Windows and Linux: runs this process as one of CEF's other processes when the command line says
/// so, and returns its exit code; returns -1 in the browser process. macOS runs helpers from their own
/// bundles, so this returns -1 there.
int oa_cef_execute_process(int argc, char** argv);

/// macOS: loads Chromium Embedded Framework.framework from the main bundle. True elsewhere.
bool oa_cef_load_library(void);

/// Starts CEF in this process. The callbacks stay in use until oa_cef_shutdown.
bool oa_cef_initialize(int argc,
                       char** argv,
                       const oa_cef_settings* settings,
                       const oa_cef_callbacks* callbacks);

/// Runs the message loop until every page closed after oa_cef_quit.
void oa_cef_run_message_loop(void);

/// Closes every page and then ends the message loop.
void oa_cef_quit(void);

/// Stops CEF after the message loop returned.
void oa_cef_shutdown(void);

/// Creates a page inside `parent` (an NSView on macOS, an HWND on Windows, an X11 window on Linux)
/// that fills it, loading `url`. The page reports page_created once CEF made it.
oa_page_id oa_cef_page_create(void* parent, int width, int height, const char* url, bool hidden);
void oa_cef_page_load(oa_page_id page, const char* url);
void oa_cef_page_command(oa_page_id page, oa_page_command command);
/// Tells Chromium whether the page is on screen, so a hidden one stops drawing and throttles.
void oa_cef_page_set_hidden(oa_page_id page, bool hidden);
/// Gives the page keyboard focus, or takes it away.
void oa_cef_page_set_focus(oa_page_id page, bool focus);
/// Windows and Linux: places the page's own window inside its parent, in device pixels.
void oa_cef_page_set_bounds(oa_page_id page, int x, int y, int width, int height);
void oa_cef_page_close(oa_page_id page);

#if defined(__APPLE__)
/// Makes NSApp an instance of GPUI's application class with the methods CEF needs on it
/// (CefAppProtocol). Call after GPUI registered its classes and before oa_cef_initialize.
bool oa_cef_mac_prepare_application(void);
/// A new, retained view to hold one page, for GPUI to place as a native view. When AppKit makes it
/// first responder, it hands keyboard focus to its page. Release it with oa_cef_mac_release_view.
void* oa_cef_mac_page_container_create(void);
void oa_cef_mac_page_container_set_page(void* container, oa_page_id page);
void oa_cef_mac_release_view(void* view);
/// Puts the window of `view` behind every other window without activating the app, for launches
/// that must leave the front app alone (`--no-activate`). The window keeps drawing as if shown.
void oa_cef_mac_order_window_back(void* view);
#endif

#ifdef __cplusplus
}  // extern "C"
#endif

#endif  // OPENARC_DESKTOP_OPENARC_CEF_H_
