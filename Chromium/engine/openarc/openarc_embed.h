// The C interface between OpenArc's Chrome engine on Windows and Linux and the GPUI shell
// (Desktop/openarc-chrome in the OpenArc repository; docs/gpui-shell.md).
//
// Chrome owns the process there: started with --openarc-shell=<library>, the engine loads the shell's
// library once the browser has started and calls its OA_CHROME_SHELL_ATTACH entry with this table. Every
// call runs on Chrome's UI thread, and so do the events.
#ifndef OPENARC_OPENARC_EMBED_H_
#define OPENARC_OPENARC_EMBED_H_

#include <stdbool.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

#define OA_CHROME_EMBED_VERSION 6u

/// A page the engine made, numbered from 1. 0 is no page.
typedef uint64_t oa_chrome_page_id;

enum {
  OA_CHROME_PAGE_BACK = 0,
  OA_CHROME_PAGE_FORWARD = 1,
  OA_CHROME_PAGE_RELOAD = 2,
  OA_CHROME_PAGE_STOP = 3,
};

/// Modifiers of a reserved key.
enum {
  OA_CHROME_KEY_SHIFT = 1 << 0,
  OA_CHROME_KEY_CONTROL = 1 << 1,
  OA_CHROME_KEY_ALT = 1 << 2,
  OA_CHROME_KEY_COMMAND = 1 << 3,
};

/// A download's state (download_updated).
enum {
  OA_CHROME_DOWNLOAD_IN_PROGRESS = 0,
  OA_CHROME_DOWNLOAD_COMPLETE = 1,
  OA_CHROME_DOWNLOAD_CANCELED = 2,
  OA_CHROME_DOWNLOAD_INTERRUPTED = 3,
};

/// What pages report. Strings are UTF-8 and live only for the call.
typedef struct oa_chrome_events {
  void* context;
  void (*page_created)(void* context, oa_chrome_page_id page);
  void (*address_changed)(void* context, oa_chrome_page_id page, const char* url);
  void (*title_changed)(void* context, oa_chrome_page_id page, const char* title);
  void (*favicon_changed)(void* context, oa_chrome_page_id page, const char* url);
  void (*loading_changed)(void* context,
                          oa_chrome_page_id page,
                          bool loading,
                          bool can_go_back,
                          bool can_go_forward);
  /// A link or script asked for a new tab or window; the page itself opens nothing.
  void (*open_requested)(void* context, oa_chrome_page_id opener, const char* url, bool foreground);
  /// The page took keyboard focus, as when it is clicked.
  void (*page_focused)(void* context, oa_chrome_page_id page);
  void (*page_closed)(void* context, oa_chrome_page_id page);
  /// Every page closed after quit; the process ends next.
  void (*all_pages_closed)(void* context);
  /// A key kept with reserve_key was pressed in a page, which never saw it.
  void (*reserved_key)(void* context, oa_chrome_page_id page, uint32_t id);
  /// Version 2. Chrome opened a page with its contents (a link with a target, window.open, an extension's tab),
  /// so its opener stays; it shows once page_attach gives it a place.
  void (*page_opened)(void* context, oa_chrome_page_id opener, oa_chrome_page_id page, const char* url, bool foreground);
  /// A find (page_find) counted `matches`; `active` is the selected one, from 1.
  void (*find_result)(void* context, oa_chrome_page_id page, int64_t matches, int64_t active, bool final_update);
  /// The page started or stopped making sound.
  void (*audible_changed)(void* context, oa_chrome_page_id page, bool audible);
  /// Version 3. The page asks for permissions: `kinds` lists them, comma-separated (camera, microphone, location,
  /// notifications, clipboard, midi, windowManagement, localFonts, idleDetection, storageAccess,
  /// multipleDownloads, other). The shell shows its prompt and answers with permission_answer.
  void (*permission_requested)(void* context,
                               oa_chrome_page_id page,
                               uint64_t prompt,
                               const char* origin,
                               const char* kinds);
  /// Chrome withdrew the prompt (the page navigated or closed): the shell takes it away unanswered.
  void (*permission_withdrawn)(void* context, oa_chrome_page_id page, uint64_t prompt);
  /// Version 4. A sign-in Chrome's password manager saw sent and would ask to save: the shell asks and keeps it;
  /// Chrome shows and saves nothing. `url` is the address of the frame whose form sent it.
  void (*password_submitted)(void* context,
                             oa_chrome_page_id page,
                             const char* url,
                             const char* username,
                             const char* password);
  /// A frame of the page has a password form, once per document; `frame` names it for page_fill_password.
  void (*password_form_found)(void* context, oa_chrome_page_id page, const char* frame, const char* url);
  /// Version 5. A download started or changed: `page` started it (0 when none of the shell's did), `download`
  /// names it for download_cancel, `path` is where it is saved, `total_bytes` is 0 when unknown, `state` an
  /// OA_CHROME_DOWNLOAD_ value.
  void (*download_updated)(void* context,
                           oa_chrome_page_id page,
                           uint32_t download,
                           const char* file_name,
                           const char* url,
                           const char* path,
                           int64_t received_bytes,
                           int64_t total_bytes,
                           int64_t bytes_per_second,
                           int state);
} oa_chrome_events;

typedef struct oa_chrome_api {
  /// OA_CHROME_EMBED_VERSION of the engine.
  uint32_t version;
  /// Where pages report; the table is copied and its context kept for the rest of the process.
  void (*set_events)(const oa_chrome_events* events);
  /// Keeps a key from every page: `windows_key_code` with exactly `modifiers` reports reserved_key with `id`.
  void (*reserve_key)(int windows_key_code, uint32_t modifiers, uint32_t id);
  /// Makes a page that fills `parent` (an X11 window on Linux, an HWND on Windows), loading `url`; page_created
  /// follows.
  oa_chrome_page_id (*page_create)(uint64_t parent, int width, int height, const char* url, bool hidden);
  void (*page_load)(oa_chrome_page_id page, const char* url);
  void (*page_command)(oa_chrome_page_id page, int command);
  void (*page_set_hidden)(oa_chrome_page_id page, bool hidden);
  void (*page_set_focus)(oa_chrome_page_id page, bool focus);
  /// Places the page's window inside its parent, in device pixels.
  void (*page_set_bounds)(oa_chrome_page_id page, int x, int y, int width, int height);
  void (*page_close)(oa_chrome_page_id page);
  /// Closes every page, then ends the process (all_pages_closed first).
  void (*quit)(void);
  /// Linux: calls `ready` on the UI thread whenever `fd` can be read, and at least every `interval_ms`.
  void (*watch_fd)(int fd, uint32_t interval_ms, void (*ready)(void* context), void* context);
  /// Version 2. Places a page page_opened reported in `parent`, as page_create does.
  bool (*page_attach)(oa_chrome_page_id page, uint64_t parent, int width, int height, bool hidden);
  /// Finds `text` forward or back; `find_next` moves on from the current match of the same text.
  void (*page_find)(oa_chrome_page_id page, const char* text, bool forward, bool find_next);
  void (*page_stop_finding)(oa_chrome_page_id page);
  void (*page_set_muted)(oa_chrome_page_id page, bool muted);
  /// Version 3. Answers permission_requested: 1 allows, 0 blocks, -1 closes the prompt without an answer.
  void (*permission_answer)(uint64_t prompt, int answer);
  /// Version 4. Fills a saved sign-in into `frame` (from password_form_found; empty is the main frame), only while
  /// the frame's address still starts with `url_prefix`, the sign-in's origin.
  void (*page_fill_password)(oa_chrome_page_id page,
                             const char* frame,
                             const char* url_prefix,
                             const char* username,
                             const char* password);
  /// Version 5. Cancels a download download_updated reported.
  void (*download_cancel)(uint32_t download);
  /// Version 6. Downloads and Save Page go to the folder at `path` (UTF-8) in every profile, as Settings chose it.
  void (*set_download_directory)(const char* path);
  /// The profile's extensions as JSON; `profile_path` falls back to the profile pages open in. free_string frees it.
  char* (*extensions_installed)(const char* profile_path);
  /// Runs an extension's toolbar action on the page in use: JSON with "kind" ("popup" with "urlString",
  /// "sidePanel" or "handled"), or NULL; free_string frees it.
  char* (*extension_run_action)(const char* profile_path, const char* extension_id);
  bool (*extension_remove)(const char* profile_path, const char* extension_id);
  void (*free_string)(char* value);
} oa_chrome_api;

/// The shell library's entry: starts the shell on Chrome's UI thread and returns 0, or not 0 when it cannot run.
typedef int (*oa_chrome_shell_attach_fn)(const oa_chrome_api* api, int argc, const char* const* argv);
#define OA_CHROME_SHELL_ATTACH "openarc_shell_attach"

#ifdef __cplusplus
}  // extern "C"
#endif

#endif  // OPENARC_OPENARC_EMBED_H_
