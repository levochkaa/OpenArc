// The C interface the GPUI shell's Rust code calls to run CEF pages (docs/gpui-shell.md).
//
// Every function runs on CEF's UI thread, which is the thread that calls oa_cef_initialize and runs
// the message loop. CEF calls the callbacks on that thread too, from inside the message loop.

#ifndef OPENARC_DESKTOP_OPENARC_CEF_H_
#define OPENARC_DESKTOP_OPENARC_CEF_H_

#include <stdbool.h>
#include <stddef.h>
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
  /// A key reserved with oa_cef_reserve_key was pressed in a page, which never saw it.
  void (*reserved_key)(void* context, oa_page_id page, uint32_t id);
  /// The page entered or left fullscreen through the Fullscreen API (`element.requestFullscreen()`); the shell
  /// gives it the whole window while it is in.
  void (*fullscreen_changed)(void* context, oa_page_id page, bool fullscreen);
} oa_cef_callbacks;

/// Modifiers of a reserved key.
enum {
  OA_KEY_SHIFT = 1 << 0,
  OA_KEY_CONTROL = 1 << 1,
  OA_KEY_ALT = 1 << 2,
  OA_KEY_COMMAND = 1 << 3,
};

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
/// The addresses in the page's history, oldest first, each handed to `add` with `list`.
void oa_cef_page_navigation_urls(oa_page_id page, void (*add)(void* list, const char* url), void* list);

/// A cookie of a page's profile. `expires` counts seconds from 1970; `same_site` is CEF's
/// cef_cookie_same_site_t (0 unspecified, 1 none, 2 lax, 3 strict).
typedef struct oa_cef_cookie {
  const char* name;
  const char* value;
  const char* domain;
  const char* path;
  bool secure;
  bool http_only;
  bool has_expires;
  double expires;
  int same_site;
} oa_cef_cookie;

/// Reads every cookie of the profile the page uses; `done` runs once on the UI thread with them, which live only
/// for the call. False, and no call, when the page or its cookies are gone.
bool oa_cef_page_cookies(oa_page_id page,
                         void (*done)(void* context, const oa_cef_cookie* cookies, size_t count),
                         void* context);
/// Tells Chromium whether the page is on screen, so a hidden one stops drawing and throttles.
void oa_cef_page_set_hidden(oa_page_id page, bool hidden);
/// Gives the page keyboard focus, or takes it away.
void oa_cef_page_set_focus(oa_page_id page, bool focus);
/// Windows and Linux: places the page's own window inside its parent, in device pixels.
void oa_cef_page_set_bounds(oa_page_id page, int x, int y, int width, int height);
void oa_cef_page_close(oa_page_id page);
/// Developer Tools for the page in a window of their own: `panel` NULL toggles them, "console" or "network" opens
/// them on that panel (closing them when they show it), "inspect" opens them with the element picker on.
void oa_cef_page_show_devtools(oa_page_id page, const char* panel);
/// Asks, as a link is clicked in a page's main frame, whether it opens in Peek instead: the navigation is cancelled.
void oa_cef_set_peeks_link(bool (*decide)(void* context, oa_page_id page, const char* from, const char* url),
                           void* context);
/// Takes the page out of fullscreen when it is in.
void oa_cef_page_exit_fullscreen(oa_page_id page);
/// Keeps a key from every page: pressing `windows_key_code` (a Windows virtual-key code, as CEF reports
/// keys on every platform) with exactly `modifiers` reports reserved_key with `id` instead.
void oa_cef_reserve_key(int windows_key_code, uint32_t modifiers, uint32_t id);

#if defined(__APPLE__)
/// Makes NSApp an instance of GPUI's application class with the methods CEF needs on it
/// (CefAppProtocol). Call after GPUI registered its classes and before oa_cef_initialize.
bool oa_cef_mac_prepare_application(void);
#endif

#ifdef __cplusplus
}  // extern "C"
#endif

#endif  // OPENARC_DESKTOP_OPENARC_CEF_H_
