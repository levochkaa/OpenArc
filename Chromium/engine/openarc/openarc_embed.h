// The C interface between OpenArc's Chrome engine on Windows and Linux and the GPUI shell
// (Desktop/openarc-chrome in the OpenArc repository; docs/gpui-shell.md).
//
// Chrome owns the process there: started with --openarc-shell=<library>, the engine loads the shell's
// library once the browser has started and calls its OA_CHROME_SHELL_ATTACH entry with this table. Every
// call runs on Chrome's UI thread, and so do the events.
#ifndef OPENARC_OPENARC_EMBED_H_
#define OPENARC_OPENARC_EMBED_H_

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

// Two experimental v13 tables used different slots after v12 for both calls and events.
// Only shells exporting this marker know the common v14 layout. Older shells get the v12 prefix.
#define OA_CHROME_EMBED_VERSION 24u
#define OA_CHROME_SHELL_V14 "openarc_shell_embed_v14"

/// A page the engine made, numbered from 1. 0 is no page.
typedef uint64_t oa_chrome_page_id;

enum {
  OA_CHROME_PAGE_BACK = 0,
  OA_CHROME_PAGE_FORWARD = 1,
  OA_CHROME_PAGE_RELOAD = 2,
  OA_CHROME_PAGE_STOP = 3,
  /// Version 7. Reloads past the cache.
  OA_CHROME_PAGE_RELOAD_IGNORING_CACHE = 4,
};

/// Modifiers of a reserved key.
enum {
  OA_CHROME_KEY_SHIFT = 1 << 0,
  OA_CHROME_KEY_CONTROL = 1 << 1,
  OA_CHROME_KEY_ALT = 1 << 2,
  OA_CHROME_KEY_COMMAND = 1 << 3,
  /// With reserve_key's modifiers: the page sees the key first, and it reports reserved_key only when the page left
  /// it alone. An engine without it keeps the key under modifiers no press has, so it never reports it.
  OA_CHROME_KEY_UNHANDLED = 1 << 30,
};

/// A download's state (download_updated).
enum {
  OA_CHROME_DOWNLOAD_IN_PROGRESS = 0,
  OA_CHROME_DOWNLOAD_COMPLETE = 1,
  OA_CHROME_DOWNLOAD_CANCELED = 2,
  OA_CHROME_DOWNLOAD_INTERRUPTED = 3,
  /// Version 23. In progress, over plain http: Chrome finishes it only after download_accept_insecure. An older shell
  /// takes it for OA_CHROME_DOWNLOAD_IN_PROGRESS.
  OA_CHROME_DOWNLOAD_INSECURE = 4,
  /// Version 24. In progress, a file that could harm the computer (its kind or its address), held and accepted as
  /// OA_CHROME_DOWNLOAD_INSECURE is; the second one comes over plain http too.
  OA_CHROME_DOWNLOAD_HARMFUL = 5,
  OA_CHROME_DOWNLOAD_INSECURE_HARMFUL = 6,
};

/// A page's JavaScript dialog (page_dialog).
enum {
  OA_CHROME_DIALOG_ALERT = 0,
  OA_CHROME_DIALOG_CONFIRM = 1,
  OA_CHROME_DIALOG_PROMPT = 2,
  /// Version 8. Leave or reload a page whose beforeunload asks: `message` is "leave" or "reload"; answered with
  /// page_dialog_answer (accept leaves or reloads).
  OA_CHROME_DIALOG_BEFORE_UNLOAD = 3,
  /// Version 8. An HTTP sign-in prompt: `origin` is the authority asking, `message` Chrome's explanation (may be
  /// empty); answered with page_login_answer.
  OA_CHROME_DIALOG_SIGN_IN = 4,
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
  /// A reserved key was pressed, before dispatch or after the page left it unhandled.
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
  /// Version 7. What the page plays: `playing` while one of its players plays, `paused` while one can resume,
  /// `video` when one has a picture, `title` the Media Session's or empty.
  void (*media_changed)(void* context,
                        oa_chrome_page_id page,
                        bool audible,
                        bool playing,
                        bool paused,
                        bool video,
                        const char* title);
  /// A video of the page went into Picture in Picture or came out.
  void (*picture_in_picture_changed)(void* context, oa_chrome_page_id page, bool active);
  /// Video (camera or display) or microphone capture changed.
  void (*capture_changed)(void* context, oa_chrome_page_id page, bool video, bool audio);
  /// The page's renderer crashed or was killed; `status` is Chromium's base::TerminationStatus.
  void (*render_process_gone)(void* context, oa_chrome_page_id page, int status);
  /// The page entered or left fullscreen through the Fullscreen API; the shell gives it the whole window and ends
  /// it with page_exit_fullscreen. Escape in the page ends it before the page sees the key.
  void (*fullscreen_changed)(void* context, oa_chrome_page_id page, bool fullscreen);
  /// The link under the pointer, empty once it leaves one.
  void (*status_changed)(void* context, oa_chrome_page_id page, const char* url);
  /// Asked, while it waits, before a frame of the page loads `url` and at each redirect: true when the shell takes
  /// the address (a web sign-in's callback, a shared page's Add button, an app's link), and Chrome cancels the
  /// navigation, so it never reaches Chrome's external protocol dialog.
  bool (*hands_over)(void* context, oa_chrome_page_id page, const char* url, bool main_frame);
  /// Asked before a link opens (`disposition` is Chromium's WindowOpenDisposition: 1 a clicked link in the current
  /// tab, 3 a foreground tab, 4 a background one, 6 a new window). True when the shell took the link for Peek.
  bool (*opens_elsewhere)(void* context, oa_chrome_page_id page, const char* url, int disposition, bool user_gesture);
  /// Asked, while it waits, as a frame's new document commits: the scripts it runs at once in the page's own world
  /// (the filter lists' hiding styles, the site's Boost, userscripts). The shell hands each to `add` with `list`,
  /// in order, before it returns.
  void (*document_scripts)(void* context,
                           oa_chrome_page_id page,
                           const char* frame_url,
                           const char* document_url,
                           bool main_frame,
                           void (*add)(void* list, const char* script),
                           void* list);
  /// A context menu was asked for in the page; Chrome shows none. `json` holds what is under the pointer:
  /// "x", "y" (DIPs from the page's top-left), "link_url", "link_text", "src_url", "has_image_contents",
  /// "media_type" (none, image, video, audio, canvas, file, plugin), "selection_text", "is_editable",
  /// "is_password_field", "spellcheck_enabled", "edit_flags" (can_undo, can_redo, can_cut, can_copy, can_paste,
  /// can_delete, can_select_all, can_edit_richly), "misspelled_word", "dictionary_suggestions", "frame_url",
  /// "page_url". page_context_command acts on it.
  void (*context_menu)(void* context, oa_chrome_page_id page, const char* json);
  /// Control, Shift, Alt or the Windows key went up in the page; `modifiers` (OA_CHROME_KEY_) are those still down.
  void (*modifier_released)(void* context, oa_chrome_page_id page, uint32_t modifiers);
  /// The page shows a JavaScript dialog (OA_CHROME_DIALOG_): the shell shows it and answers with page_dialog_answer.
  /// `origin` is the asking frame's.
  void (*page_dialog)(void* context,
                      oa_chrome_page_id page,
                      uint64_t dialog,
                      int kind,
                      const char* origin,
                      const char* message,
                      const char* default_prompt);
  /// Chrome took the dialog away unanswered (the page navigated or closed).
  void (*page_dialog_closed)(void* context, oa_chrome_page_id page, uint64_t dialog);
} oa_chrome_events;

/// Version 12. What a Picture in Picture window plays and offers (picture_in_picture_state). Strings live only for
/// the call.
typedef struct oa_chrome_pip_state {
  bool visible;
  /// The window went: the last state of this window.
  bool closed;
  bool playing;
  bool ended;
  bool play_pause;
  bool playback_controls;
  bool live;
  bool muted;
  bool mute_control;
  bool previous_track;
  bool next_track;
  bool skip_ad;
  bool microphone;
  bool microphone_muted;
  bool camera;
  bool camera_on;
  bool hang_up;
  /// The site's origin stays on screen until the window has been used.
  bool title_required;
  /// Chrome's own prompt (automatic Picture in Picture) is in the window and takes the clicks.
  bool prompt_shown;
  bool has_volume;
  double position;
  double duration;
  double rate;
  /// From 0 to 1, when has_volume.
  double volume;
  double natural_width;
  double natural_height;
  /// The site's origin.
  const char* source_title;
  /// The window's own: its HWND on Windows, its X11 window on Linux; 0 once closed.
  uint64_t native_window;
} oa_chrome_pip_state;

/// Version 11. Events added after oa_chrome_events, which the engine copies whole and so cannot grow: `size` is the
/// length of the prefix offered by the shell, and the engine reads only the members it covers. Set with set_more_events.
typedef struct oa_chrome_more_events {
  size_t size;
  void* context;
  /// The page asks to be shown (window.focus(), a notification's click handler focusing its page): the shell shows
  /// its tab and brings its window forward. Without this member Chrome activates the tab in its hidden window.
  void (*page_activate)(void* context, oa_chrome_page_id page);
  /// A site's notification (`new Notification`, a service worker's showNotification) for the shell to post as the
  /// system's own; a later one with the same `notification` replaces it. `page` made it, or shows its site (0 when
  /// none is open); `origin` is the site's, `icon_png` the notification's icon as PNG (NULL when it has none),
  /// `buttons` its action buttons' titles, one per line (empty for none). The shell answers with
  /// notification_click and notification_close. Without this member Chrome shows its own popup.
  void (*notification_shown)(void* context,
                             uint64_t notification,
                             oa_chrome_page_id page,
                             const char* origin,
                             const char* title,
                             const char* body,
                             const uint8_t* icon_png,
                             size_t icon_png_size,
                             const char* buttons,
                             bool silent);
  /// The site or Chrome took the notification away.
  void (*notification_closed)(void* context, uint64_t notification);
  /// Chrome is about to show the window of `page`'s Developer Tools (`window`: an HWND on Windows, an X11 window on
  /// Linux), the first time or again: the shell docks it beside the page, out of sight until laid out. Called while
  /// Chrome waits, possibly inside one of the shell's own calls (page_context_command). Added after version 11
  /// without a new version: an engine whose table ends before it never calls it, and an older shell's `size` leaves
  /// it out.
  void (*devtools_will_show)(void* context, oa_chrome_page_id page, uint64_t window);
  /// Version 12. A Picture in Picture window (`window`, numbered from 1) opened or changed: the shell draws its
  /// controls over it (Chrome's own hide once it sends "attach" through pip_command) until a state says `closed`.
  /// Without this member Chrome's own controls stay.
  void (*picture_in_picture_state)(void* context, uint64_t window, const oa_chrome_pip_state* state);
  /// Version 14. The page's connection changed (a navigation, a certificate error, insecure content,
  /// a Safe Browsing verdict): `level` as Chromium's security_state::SecurityLevel numbers it,
  /// 0 none (not a web page), 3 secure, 5 dangerous, 6 warning (plain http, insecure passive content). Without a verdict
  /// the shell cannot show a secure lock.
  void (*security_changed)(void* context, oa_chrome_page_id page, const char* url, int level);
  /// Version 14. The page's getDisplayMedia() (`origin` the asking frame's): the shell shows its picker and answers
  /// with display_media_answer. Without this member Chrome shows its own picker.
  void (*display_media_requested)(void* context, oa_chrome_page_id page, uint64_t request, const char* origin);
  /// Version 14. `page` started, moved or stopped sharing a tab: `shared` is the page now shared, 0 once it shares no
  /// tab (it stopped, or shares a screen or a window). The shell offers Share This Tab Instead on its other tabs
  /// meanwhile (page_share_tab_instead).
  void (*tab_share_changed)(void* context, oa_chrome_page_id page, oa_chrome_page_id shared);
  /// Resolve a profile directory name (for example "Default") on the UI thread. The shell must call
  /// reply(result, path) synchronously. The UTF-8 path lives only for the duration of the reply.
  void (*download_directory)(const char* profile, void* result, void (*reply)(void* result, const char* path));
  /// Replaces display_media_requested when present. Sources is a JSON array of {id, name, kind} from
  /// Chromium's desktop picker lists. Only a returned id or a tab can be chosen for this request.
  void (*display_media_sources)(void* context, oa_chrome_page_id page, uint64_t request, const char* origin,
                                const char* sources);
  /// A validated chrome.sidePanel.open or close, addressed to the owning tab.
  void (*extension_panel)(void* context, oa_chrome_page_id page, const char* url, bool open, bool contextual);
} oa_chrome_more_events;

typedef struct oa_chrome_api {
  /// OA_CHROME_EMBED_VERSION of the engine.
  uint32_t version;
  /// Where pages report; the table is copied and its context kept for the rest of the process.
  void (*set_events)(const oa_chrome_events* events);
  /// Keeps a key from every page: `windows_key_code` with exactly `modifiers` reports reserved_key with `id`; with
  /// OA_CHROME_KEY_UNHANDLED, only once the page left it alone.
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
  /// the frame's security origin matches `url_prefix`, including scheme and effective port.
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
  /// Version 7. The process that renders the page, 0 without one.
  int64_t (*page_renderer_process_id)(oa_chrome_page_id page);
  /// Takes the page out of fullscreen (fullscreen_changed follows).
  void (*page_exit_fullscreen)(oa_chrome_page_id page);
  /// A Media Session action: "play", "pause", "previoustrack" or "nexttrack".
  void (*page_control_media)(oa_chrome_page_id page, const char* action);
  /// The volume of the page's audio and video elements, from 0 to 1.
  void (*page_set_media_volume)(oa_chrome_page_id page, double volume);
  /// Puts the page's playing video into Picture in Picture, or takes it out.
  void (*page_set_picture_in_picture)(oa_chrome_page_id page, bool active);
  /// Runs `script` in the page's main frame and main world; `done` gets the value as text (a string as it is,
  /// numbers and booleans written out), NULL for none, on the UI thread after the call returned.
  void (*page_evaluate)(oa_chrome_page_id page,
                        const char* script,
                        void (*done)(void* context, const char* result),
                        void* context);
  /// Acts on the page's last context_menu: inspect, copy_image (at x, y), save_image and save_link (`argument` the
  /// address; into the download folder, with the page as referrer), undo, redo, cut, copy, paste, paste_plain,
  /// delete, select_all, replace_misspelling and add_to_dictionary (`argument` the word), devtools (opens or closes
  /// the page's Developer Tools, in a window of their own), cast (Chrome's Cast dialog over the page; an engine
  /// without it ignores the command). devtools_dock_side, for any `page` (0 too), tells the side the shell docks
  /// Developer Tools at, `argument` "0" right, "1" bottom, "2" left, "3" a window of their own: the open tools of the
  /// shell's pages show their frontend's close button while docked, as Chrome's docked tools do, and so do tools that
  /// load later (right until told otherwise; an engine built before it ignores the command). extension_command, for
  /// any `page`, runs an extension's named command on the page in use as its shortcut does, `argument` the profile's
  /// path, the extension's id and the command's name, a line each (an engine built before it ignores the command).
  void (*page_context_command)(oa_chrome_page_id page, const char* command, const char* argument, int x, int y);
  /// Saves the page to `path`: `format` 0 the complete page with its files, 1 one MHTML file, 2 the HTML alone.
  bool (*page_save)(oa_chrome_page_id page, const char* path, int format);
  /// The page's zoom level: 0 is 100 %, each step of 1 a factor of 1.2.
  double (*page_zoom_level)(oa_chrome_page_id page);
  void (*page_set_zoom_level)(oa_chrome_page_id page, double level);
  /// The page profile's content setting `kind` (location, notifications, clipboard, popups, sound,
  /// automaticDownloads, midi, windowManagement, localFonts, idleDetection, autoPictureInPicture; an engine built
  /// after version 11 also camera, microphone, javascript and cookies) for the site of `url`, or the profile's
  /// default for an empty one, as Chromium's ContentSetting; -1 for an unknown kind.
  int (*page_content_setting)(oa_chrome_page_id page, const char* url, const char* kind);
  /// Sets it; 0 is the default.
  void (*page_set_content_setting)(oa_chrome_page_id page, const char* url, const char* kind, int value);
  /// Answers page_dialog: `accept` OK or Cancel, `text` a prompt's answer.
  void (*page_dialog_answer)(uint64_t dialog, bool accept, const char* text);
  /// The built-in blocker: `filter` decides for every request of a frame and every child frame's navigation
  /// whether it fails with ERR_BLOCKED_BY_CLIENT. `source_url` is the requesting frame's address (NULL when not a
  /// web page), `document_url` the page's, `type` the resource type as blink::mojom::ResourceType (and CEF) number
  /// them. Called on the UI thread; NULL blocks nothing.
  void (*set_request_filter)(bool (*filter)(void* context,
                                            const char* url,
                                            const char* source_url,
                                            const char* document_url,
                                            int64_t type),
                             void* context);
  /// Version 8. Answers an OA_CHROME_DIALOG_SIGN_IN prompt: `username` NULL cancels (as page_dialog_answer does).
  void (*page_login_answer)(uint64_t dialog, const char* username, const char* password);
  /// Prints the page through the system's print dialog.
  void (*page_print)(oa_chrome_page_id page);
  /// Version 9. Sends a DevTools protocol method to the page's own session (Input, Runtime, Accessibility, Page,
  /// DOM, …), as the macOS layer's executeDevToolsMethod does: `done` gets the reply's "result" object as JSON, or
  /// NULL when the method failed or the page went, on the UI thread after the call returned.
  void (*page_devtools)(oa_chrome_page_id page,
                        const char* method,
                        const char* params_json,
                        void (*done)(void* context, const char* result_json),
                        void* context);
  /// Version 10. As page_create, in the profile whose folder is `profile_path` (NULL or empty: the profile pages
  /// open in; a folder Chrome has not loaded yet is loaded first), or with `off_the_record` in that profile's
  /// off-the-record profile, which keeps nothing and goes once its last page has closed.
  oa_chrome_page_id (*page_create_in_profile)(uint64_t parent,
                                              int width,
                                              int height,
                                              const char* url,
                                              bool hidden,
                                              const char* profile_path,
                                              bool off_the_record);
  /// Version 11. Where the events of oa_chrome_more_events go; the table is copied up to its `size`.
  void (*set_more_events)(const oa_chrome_more_events* events);
  /// The person clicked a notification notification_shown reported: `button` is the action button's index, -1 the
  /// notification itself. The site's click handler runs (a page without one opens the site).
  void (*notification_click)(uint64_t notification, int button);
  /// The notification went from the screen: `by_user` when the person dismissed it.
  void (*notification_close)(uint64_t notification, bool by_user);
  /// Version 12. A command from the controls over a Picture in Picture window: "attach" (Chrome's own controls hide
  /// for good), "playPause", "seekBy" and "seekTo" (seconds in `value`), "previousTrack", "nextTrack", "skipAd",
  /// "toggleMicrophone", "toggleCamera", "hangUp", "toggleMute", "setVolume" (0 to 1), "backToTab", "minimize",
  /// "close" and "refresh".
  void (*pip_command)(uint64_t window, const char* command, double value);
  /// The window's frame and its screen's work area, each x, y, width and height in DIPs from the screen's top left;
  /// false once it is gone.
  bool (*pip_frames)(uint64_t window, double* frame, double* work_area);
  /// Moves and sizes the window, in DIPs.
  void (*pip_set_frame)(uint64_t window, double x, double y, double width, double height);
  /// Version 14. Removes all keys registered through reserve_key before the shell installs a new keymap.
  void (*clear_reserved_keys)(void);
  /// Version 14. Answers display_media_requested: `tab` shares that page as a tab; otherwise `media_id` names a
  /// screen or a window as DesktopMediaID writes it ("screen:-1:0" is every screen, "window:<HWND or X11 window>:0"),
  /// and NULL or empty refuses, as Cancel does.
  void (*display_media_answer)(uint64_t request, const char* media_id, oa_chrome_page_id tab);
  /// Shares `tab` in place of the tab `page` shares now; false when it shares none, or `tab` is that tab or `page`.
  bool (*page_share_tab_instead)(oa_chrome_page_id page, oa_chrome_page_id tab);
  /// Version 15. Whether the profile's extension is now in the requested state.
  bool (*extension_set_enabled)(const char* profile_path, const char* extension_id, bool enabled);
  /// Capture Image in the page's own profile. The PNG is valid during the callback only.
  void (*page_download_image)(oa_chrome_page_id page,
                              const char* url,
                              void (*done)(void* context, const uint8_t* bytes, size_t size),
                              void* context);
  /// Version 16. The profile directory name comes from the requesting frame, null for private browsing.
  void (*set_profile_request_filter)(bool (*filter)(void* context,
                                                   const char* url,
                                                   const char* source_url,
                                                   const char* document_url,
                                                   int64_t type,
                                                   const char* profile),
                                     void* context);
  /// Version 17. Linux Ozone headless pages for the Wayland shell. Both slots are NULL on Windows.
  /// One callback on the UI thread with a borrowed premultiplied BGRA frame, or NULL if unavailable.
  void (*page_frame)(oa_chrome_page_id page,
                     void (*done)(void* context, const uint8_t* bgra, int width, int height, int stride),
                     void* context);
  /// Kind: 0 move, 1 down, 2 up, 3 leave, 4 wheel, 5 key down, 6 key up, 7 committed text.
  /// Coordinates and wheel offsets in device pixels. Button: 0 none, 1 left, 2 middle, 3 right.
  /// Modifiers as OA_CHROME_KEY_*, Windows virtual key code, optional text in UTF-8.
  void (*page_input)(oa_chrome_page_id page, int kind, float x, float y, float dx, float dy, int button,
                     int clicks, int modifiers, int key_code, const char* text);
  /// Version 18. Offscreen page scale in device pixels per DIP. With Ozone
  /// headless, create/attach with parent=0 and the initial size in DIPs, then
  /// set this scale before page_set_bounds (which still takes device pixels).
  void (*page_scale)(oa_chrome_page_id page, float scale);
  /// Version 19. Receives UTF-8 text copied by Ozone headless (NULL unregisters).
  /// Before a user paste, page_input kind 8 imports shell text without notifying
  /// the sink. An empty string clears Chrome's private clipboard.
  void (*set_clipboard_sink)(void (*sink)(const char* text));
  /// Version 20. Ask on the UI thread right before page_frame. While the answer stays the same, page_frame would
  /// return the pixels it returned then. 0: unknown, read the frame. NULL on Windows.
  uint64_t (*page_frame_serial)(oa_chrome_page_id page);

  /// Version 21. An offscreen page remains selected, but its Wayland surface is not
  /// being presented. Let Chromium apply its media and capture exceptions.
  void (*page_set_occluded)(oa_chrome_page_id page, bool occluded);

  /// Version 22. Places the page inside its own window, in device pixels, for a shell that keeps that window as large
  /// as the browser window and clips it to the page's frame. When only the page's size changes, the window keeps the
  /// last picture until the page has drawn the new size, so what stands still in the frame stays still. The shell
  /// moves and sizes the window itself; page_set_bounds, which fits the page to its window, ends this.
  void (*page_set_frame)(oa_chrome_page_id page, int x, int y, int width, int height);

  /// Version 23. Lets a download reported as OA_CHROME_DOWNLOAD_INSECURE, or since version 24 as one of the _HARMFUL
  /// states, finish; download_cancel refuses it.
  void (*download_accept_insecure)(uint32_t download);
} oa_chrome_api;

/// The shell library's entry: starts the shell on Chrome's UI thread and returns 0, or not 0 when it cannot run.
typedef int (*oa_chrome_shell_attach_fn)(const oa_chrome_api* api, int argc, const char* const* argv);
#define OA_CHROME_SHELL_ATTACH "openarc_shell_attach"

#ifdef __cplusplus
}  // extern "C"
#endif

#endif  // OPENARC_OPENARC_EMBED_H_
