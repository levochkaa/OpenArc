// WebKitGTK pages for the GPUI shell on Linux (docs/engine-switching.md): a WebKitWebView in an offscreen window
// on Wayland or a GTK popup inside the shell's page holder on X11. WebKitGTK 4.1 (GTK 3) is loaded with
// dlopen, so the shell starts without it; GTK 3 because GTK 4 cannot put a window into a foreign X11 window, and
// Chrome's process loads GTK 3 for its own dialogs. GLib's main context runs on the launch engine's UI thread.
// Chromium's UI loop on Linux is GLib's (MessagePumpGlib), which runs WebKitGTK's sources itself; where the loop
// is not, a helper thread polls the context's descriptors and wakes that loop through an eventfd (oa_wv_loop_fd),
// whose watcher runs oa_wv_pump. Every other function runs on that thread.

#define _GNU_SOURCE 1
#define G_DISABLE_CAST_CHECKS 1
#define GDK_DISABLE_DEPRECATION_WARNINGS 1
#include <X11/Xlib.h>
#include <X11/XKBlib.h>
#include <cairo.h>
#include <dlfcn.h>
#include <gdk/gdkx.h>
#include <gtk/gtk.h>
#include <jsc/jsc.h>
#include <libsoup/soup.h>
#include <poll.h>
#include <pthread.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/eventfd.h>
#include <unistd.h>
#include <webkit2/webkit2.h>

typedef uint64_t oa_page_id;

// GTK's print dialog (gtk/gtkunixprint.h, which sits outside GTK's include folder).
typedef struct _GtkPrintUnixDialog GtkPrintUnixDialog;
GtkWidget* gtk_print_unix_dialog_new(const gchar* title, GtkWindow* parent);
GtkPrintSettings* gtk_print_unix_dialog_get_settings(GtkPrintUnixDialog* dialog);
GtkPageSetup* gtk_print_unix_dialog_get_page_setup(GtkPrintUnixDialog* dialog);

// The functions the layer calls, resolved from the loaded libraries.
#define OA_FUNCTIONS(X)                                \
  X(cairo_image_surface_get_data)                      \
  X(cairo_image_surface_get_format)                    \
  X(cairo_image_surface_get_stride)                    \
  X(cairo_surface_flush)                               \
  X(cairo_surface_get_type)                            \
  X(g_strdup)                                          \
  X(g_utf8_get_char)                                   \
  X(gdk_display_get_default_seat)                      \
  X(gdk_event_free)                                    \
  X(gdk_event_new)                                     \
  X(gdk_event_set_device)                              \
  X(gdk_keymap_get_entries_for_keyval)                 \
  X(gdk_keymap_get_for_display)                        \
  X(gdk_seat_get_keyboard)                             \
  X(gdk_seat_get_pointer)                              \
  X(gdk_unicode_to_keyval)                             \
  X(gtk_offscreen_window_get_surface)                  \
  X(gtk_offscreen_window_new)                          \
  X(gtk_widget_event)                                  \
  X(gtk_widget_get_realized)                           \
  X(gtk_widget_has_focus)                              \
  X(gtk_widget_reparent)                               \
  X(gtk_widget_send_focus_change)                      \
  X(gtk_widget_set_size_request)                       \
  X(webkit_web_view_execute_editing_command_with_argument)\
  X(gdk_selection_owner_get)                           \
  X(gtk_clipboard_get)                                 \
  X(gtk_clipboard_set_text)                            \
  X(gtk_clipboard_wait_for_text)                       \
  X(cairo_create)                                      \
  X(cairo_destroy)                                     \
  X(cairo_image_surface_create)                        \
  X(cairo_image_surface_get_height)                    \
  X(cairo_image_surface_get_width)                     \
  X(cairo_paint)                                       \
  X(cairo_scale)                                       \
  X(cairo_set_source_surface)                          \
  X(cairo_surface_destroy)                             \
  X(cairo_surface_write_to_png_stream)                 \
  X(cairo_translate)                                   \
  X(g_app_info_launch_default_for_uri)                 \
  X(g_bytes_get_data)                                  \
  X(g_bytes_new)                                       \
  X(g_bytes_unref)                                     \
  X(g_date_time_new_from_unix_utc)                     \
  X(g_date_time_to_unix)                               \
  X(g_date_time_unref)                                 \
  X(g_error_free)                                      \
  X(g_error_new_literal)                               \
  X(g_file_new_for_path)                               \
  X(g_filename_to_uri)                                 \
  X(g_free)                                            \
  X(g_idle_add_full)                                   \
  X(g_list_free)                                       \
  X(g_main_context_acquire)                            \
  X(g_main_context_default)                            \
  X(g_main_context_iteration)                          \
  X(g_main_context_is_owner)                           \
  X(g_main_context_get_thread_default)                 \
  X(g_main_context_prepare)                            \
  X(g_main_context_query)                              \
  X(g_main_context_release)                            \
  X(g_memory_input_stream_new_from_bytes)              \
  X(g_object_get)                                      \
  X(g_object_new)                                      \
  X(g_object_ref)                                      \
  X(g_object_set)                                      \
  X(g_object_unref)                                    \
  X(g_quark_from_static_string)                        \
  X(g_signal_connect_data)                             \
  X(g_signal_handlers_disconnect_matched)              \
  X(g_strfreev)                                        \
  X(g_tls_certificate_get_issuer)                      \
  X(g_variant_builder_add)                             \
  X(g_variant_builder_end)                             \
  X(g_variant_builder_init)                            \
  X(g_variant_new_string)                              \
  X(gdk_window_get_display)                            \
  X(gdk_x11_display_get_xdisplay)                      \
  X(gdk_x11_window_get_xid)                            \
  X(gtk_container_add)                                 \
  X(gtk_init_check)                                    \
  X(gtk_widget_destroy)                                \
  X(gtk_widget_get_scale_factor)                       \
  X(gtk_widget_get_window)                             \
  X(gtk_widget_grab_focus)                             \
  X(gtk_widget_hide)                                   \
  X(gtk_widget_realize)                                \
  X(gtk_widget_show)                                   \
  X(gtk_widget_show_all)                               \
  X(gtk_window_move)                                   \
  X(gtk_window_new)                                    \
  X(gtk_window_resize)                                 \
  X(jsc_value_is_null)                                 \
  X(jsc_value_is_undefined)                            \
  X(jsc_value_to_json)                                 \
  X(jsc_value_to_string)                               \
  X(soup_cookie_free)                                  \
  X(soup_cookie_get_domain)                            \
  X(soup_cookie_get_expires)                           \
  X(soup_cookie_get_http_only)                         \
  X(soup_cookie_get_name)                              \
  X(soup_cookie_get_path)                              \
  X(soup_cookie_get_same_site_policy)                  \
  X(soup_cookie_get_secure)                            \
  X(soup_cookie_get_value)                             \
  X(soup_cookie_new)                                   \
  X(soup_cookie_set_expires)                           \
  X(soup_cookie_set_http_only)                         \
  X(soup_cookie_set_same_site_policy)                  \
  X(soup_cookie_set_secure)                            \
  X(soup_message_new)                                  \
  X(soup_session_new)                                  \
  X(soup_session_send_and_read_async)                  \
  X(soup_session_send_and_read_finish)                 \
  X(webkit_back_forward_list_get_back_list)            \
  X(webkit_back_forward_list_get_current_item)         \
  X(webkit_back_forward_list_get_forward_list)         \
  X(webkit_back_forward_list_get_nth_item)             \
  X(webkit_back_forward_list_item_get_title)           \
  X(webkit_back_forward_list_item_get_uri)             \
  X(webkit_cookie_manager_add_cookie)                  \
  X(webkit_cookie_manager_add_cookie_finish)           \
  X(webkit_cookie_manager_delete_cookie)               \
  X(webkit_cookie_manager_get_all_cookies)             \
  X(webkit_cookie_manager_get_all_cookies_finish)      \
  X(webkit_cookie_manager_get_cookies)                 \
  X(webkit_cookie_manager_get_cookies_finish)          \
  X(webkit_download_cancel)                            \
  X(webkit_download_get_received_data_length)          \
  X(webkit_download_get_request)                       \
  X(webkit_download_get_response)                      \
  X(webkit_download_get_web_view)                      \
  X(webkit_download_set_allow_overwrite)               \
  X(webkit_download_set_destination)                   \
  X(webkit_find_controller_count_matches)              \
  X(webkit_find_controller_search)                     \
  X(webkit_find_controller_search_finish)              \
  X(webkit_find_controller_search_next)                \
  X(webkit_find_controller_search_previous)            \
  X(webkit_geolocation_permission_request_get_type)    \
  X(webkit_javascript_result_get_js_value)             \
  X(webkit_navigation_action_get_modifiers)            \
  X(webkit_navigation_action_get_mouse_button)         \
  X(webkit_navigation_action_get_navigation_type)      \
  X(webkit_navigation_action_get_request)              \
  X(webkit_navigation_action_is_user_gesture)          \
  X(webkit_navigation_policy_decision_get_navigation_action) \
  X(webkit_permission_request_allow)                   \
  X(webkit_permission_request_deny)                    \
  X(webkit_policy_decision_download)                   \
  X(webkit_policy_decision_ignore)                     \
  X(webkit_print_operation_new)                        \
  X(webkit_response_policy_decision_get_request)       \
  X(webkit_response_policy_decision_is_main_frame_main_resource) \
  X(webkit_response_policy_decision_is_mime_type_supported) \
  X(webkit_security_origin_new_for_uri)                \
  X(webkit_security_origin_to_string)                  \
  X(webkit_security_origin_unref)                      \
  X(webkit_settings_set_enable_developer_extras)       \
  X(webkit_settings_set_enable_encrypted_media)        \
  X(webkit_settings_set_enable_fullscreen)             \
  X(webkit_settings_set_enable_media_stream)           \
  X(webkit_settings_set_enable_webrtc)                 \
  X(webkit_settings_set_javascript_can_open_windows_automatically) \
  X(webkit_settings_set_media_playback_requires_user_gesture) \
  X(webkit_uri_request_get_uri)                        \
  X(webkit_uri_response_get_suggested_filename)        \
  X(webkit_uri_response_get_content_length)            \
  X(webkit_uri_scheme_request_finish_error)            \
  X(webkit_uri_scheme_request_finish_with_response)    \
  X(webkit_uri_scheme_request_get_uri)                 \
  X(webkit_uri_scheme_response_new)                    \
  X(webkit_uri_scheme_response_set_content_type)       \
  X(webkit_uri_scheme_response_set_status)             \
  X(webkit_user_content_filter_store_fetch_identifiers) \
  X(webkit_user_content_filter_store_fetch_identifiers_finish) \
  X(webkit_user_content_filter_store_load)             \
  X(webkit_user_content_filter_store_load_finish)      \
  X(webkit_user_content_filter_store_new)              \
  X(webkit_user_content_filter_store_remove)           \
  X(webkit_user_content_filter_store_save)             \
  X(webkit_user_content_filter_store_save_finish)      \
  X(webkit_user_content_filter_unref)                  \
  X(webkit_user_content_filter_ref)                    \
  X(webkit_user_content_manager_add_filter)            \
  X(webkit_user_content_manager_add_script)            \
  X(webkit_user_content_manager_new)                   \
  X(webkit_user_content_manager_register_script_message_handler) \
  X(webkit_user_content_manager_remove_all_filters)    \
  X(webkit_user_content_manager_remove_all_scripts)    \
  X(webkit_user_media_permission_is_for_display_device) \
  X(webkit_user_media_permission_is_for_audio_device)  \
  X(webkit_user_media_permission_is_for_video_device)  \
  X(webkit_user_media_permission_request_get_type)     \
  X(webkit_user_script_new)                            \
  X(webkit_user_script_new_for_world)                  \
  X(webkit_user_script_unref)                          \
  X(webkit_web_context_get_website_data_manager)       \
  X(webkit_website_data_manager_clear)                 \
  X(webkit_website_data_manager_clear_finish)          \
  X(webkit_web_context_get_cookie_manager)             \
  X(webkit_web_context_get_security_manager)           \
  X(webkit_web_context_new_ephemeral)                  \
  X(webkit_web_context_new_with_website_data_manager)  \
  X(webkit_web_context_register_uri_scheme)            \
  X(webkit_web_context_set_cache_model)                \
  X(webkit_web_inspector_show)                         \
  X(webkit_web_inspector_detach)                       \
  X(webkit_web_inspector_close)                        \
  X(webkit_web_inspector_get_web_view)                 \
  X(webkit_web_resource_get_uri)                       \
  X(webkit_web_resource_get_data)                      \
  X(webkit_web_resource_get_data_finish)               \
  X(webkit_web_view_call_async_javascript_function)    \
  X(webkit_web_view_call_async_javascript_function_finish) \
  X(webkit_web_view_can_execute_editing_command)       \
  X(webkit_web_view_can_go_back)                       \
  X(webkit_web_view_can_go_forward)                    \
  X(webkit_web_view_evaluate_javascript)               \
  X(webkit_web_view_evaluate_javascript_finish)        \
  X(webkit_web_view_execute_editing_command)           \
  X(webkit_web_view_get_back_forward_list)             \
  X(webkit_web_view_get_context)                       \
  X(webkit_web_view_get_find_controller)               \
  X(webkit_web_view_get_inspector)                     \
  X(webkit_web_view_get_is_muted)                      \
  X(webkit_web_view_get_main_resource)                 \
  X(webkit_web_view_get_settings)                      \
  X(webkit_web_view_get_snapshot)                      \
  X(webkit_web_view_get_snapshot_finish)               \
  X(webkit_web_view_get_title)                         \
  X(webkit_web_view_get_tls_info)                      \
  X(webkit_web_view_get_type)                          \
  X(webkit_web_view_get_uri)                           \
  X(webkit_web_view_get_zoom_level)                    \
  X(webkit_web_view_go_back)                           \
  X(webkit_web_view_go_forward)                        \
  X(webkit_web_view_go_to_back_forward_list_item)      \
  X(webkit_web_view_is_loading)                        \
  X(webkit_web_view_load_alternate_html)               \
  X(webkit_web_view_load_uri)                          \
  X(webkit_web_view_reload)                            \
  X(webkit_web_view_reload_bypass_cache)               \
  X(webkit_web_view_save_to_file)                      \
  X(webkit_web_view_set_is_muted)                      \
  X(webkit_web_view_set_zoom_level)                    \
  X(webkit_web_view_stop_loading)                      \
  X(webkit_website_data_manager_get_cookie_manager)    \
  X(webkit_website_data_manager_new)                   \
  X(webkit_website_data_manager_new_ephemeral)         \
  X(webkit_hit_test_result_context_is_link)            \
  X(webkit_hit_test_result_get_link_uri)               \
  X(webkit_find_controller_search_finish)              \
  X(g_get_monotonic_time)                              \
  X(g_byte_array_unref)                                \
  X(g_action_activate)                                 \
  X(webkit_script_dialog_ref)                          \
  X(webkit_script_dialog_unref)                        \
  X(webkit_script_dialog_get_dialog_type)              \
  X(webkit_script_dialog_get_message)                  \
  X(webkit_script_dialog_confirm_set_confirmed)        \
  X(webkit_script_dialog_prompt_get_default_text)      \
  X(webkit_script_dialog_prompt_set_text)              \
  X(webkit_script_dialog_close)                        \
  X(webkit_context_menu_get_items)                     \
  X(webkit_context_menu_item_get_gaction)              \
  X(webkit_context_menu_item_get_stock_action)         \
  X(webkit_hit_test_result_context_is_image)           \
  X(webkit_hit_test_result_context_is_media)           \
  X(webkit_hit_test_result_context_is_editable)        \
  X(webkit_hit_test_result_context_is_selection)       \
  X(webkit_hit_test_result_get_link_label)             \
  X(webkit_hit_test_result_get_image_uri)              \
  X(webkit_hit_test_result_get_media_uri)              \
  X(webkit_web_view_download_uri)                      \
  X(jsc_value_to_double)                               \
  X(jsc_value_is_number)                               \
  X(jsc_value_object_get_property)                     \
  X(jsc_value_is_object)                               \
  X(gtk_window_set_keep_above)                         \
  X(gdk_x11_display_error_trap_pop)                    \
  X(gdk_x11_display_error_trap_push)                   \
  X(gdk_x11_display_error_trap_pop_ignored)            \
  X(g_timeout_add)                                     \
  X(gtk_window_set_title)                              \
  X(gtk_window_set_default_size)                       \
  X(gtk_window_get_size)                               \
  X(gdk_screen_get_default)                            \
  X(gdk_screen_get_width)                              \
  X(gdk_screen_get_height)                             \
  X(gtk_print_unix_dialog_new)                         \
  X(gtk_print_unix_dialog_get_settings)                \
  X(gtk_print_unix_dialog_get_page_setup)              \
  X(gtk_window_present)                                \
  X(webkit_print_operation_set_print_settings)         \
  X(webkit_print_operation_set_page_setup)             \
  X(webkit_print_operation_print)

#define OA_DECLARE(name) static __typeof__(&name) p_##name;
OA_FUNCTIONS(OA_DECLARE)
#undef OA_DECLARE
#define F(name) (p_##name)

// Not every function above exists in every WebKitGTK 4.1; the layer runs when these do.
static const char* const kRequired[] = {"gtk_init_check", "webkit_web_view_get_type", "webkit_web_view_load_uri",
                                        "webkit_web_context_new_with_website_data_manager",
                                        "webkit_web_view_call_async_javascript_function", "g_main_context_iteration"};

typedef void (*oa_add_text)(void* list, const char* text);
typedef void (*oa_done)(void* context, const char* value);
typedef void (*oa_done_bytes)(void* context, const uint8_t* data, size_t length);

typedef struct {
  void* context;
  void (*page_created)(void*, oa_page_id);
  void (*address_changed)(void*, oa_page_id, const char*);
  void (*security_changed)(void*, oa_page_id, const char* uri, const char* resource_uri, bool certificate,
                           bool errors, bool ran_insecure, bool displayed_insecure);
  void (*title_changed)(void*, oa_page_id, const char*);
  void (*loading_changed)(void*, oa_page_id, bool, bool, bool);
  void (*open_requested)(void*, oa_page_id, const char*, bool);
  void (*page_closed)(void*, oa_page_id);
  void (*page_focused)(void*, oa_page_id);
  void (*page_opened)(void*, oa_page_id, oa_page_id, const char*, bool);
  void (*find_result)(void*, oa_page_id, int64_t, int64_t);
  void (*status_changed)(void*, oa_page_id, const char*);
  void (*permission_requested)(void*, oa_page_id, uint64_t, const char*, const char*);
  void (*permission_withdrawn)(void*, oa_page_id, uint64_t);
  void (*download_updated)(void*, oa_page_id, uint32_t, const char*, const char*, const char*, int64_t, int64_t,
                           int64_t, int, const char*);
  // The page's main frame starts loading `url`: the layer asks for the scripts and the blocker's lists to install.
  void (*navigation_started)(void*, oa_page_id, const char*);
  // A message from the page's scripts: `{kind, value}` as JSON.
  void (*script_message)(void*, oa_page_id, const char*);
  // An internal address: its status (0: taken) and HTML through `add`.
  int (*internal_page)(void*, const char*, oa_add_text, void*);
  bool (*app_link)(oa_page_id page, const char* url);
  // The page finished loading (favicon, source pages).
  void (*load_finished)(void*, oa_page_id);
  // A key kept for the window: its id, or -1 to let the page have it.
  int (*reserved_key)(void*, oa_page_id, int key_code, unsigned modifiers, bool after);
  // The page's download folder and a unique file name in it for `suggested`, through `add`.
  void (*download_folder)(void*, oa_page_id, oa_add_text, void*, void*);
  void (*download_path)(void*, const char* folder, const char* suggested, oa_add_text, void*);
  // A navigation of the page, in its main frame or a child frame, to `url`: the layer adds the scripts for frames
  // at that address (guarded to child frames), as the Mac's WebKit pages add them per frame.
  void (*frame_navigation)(void*, oa_page_id, const char* url);
  // The page's video went into Picture in Picture (its own window) or came back.
  void (*picture_in_picture_changed)(void*, oa_page_id, bool);
  // The page shown at a `view-source:` address for the source `text`, through `add`.
  void (*source_page)(void*, const char* address, const char* text, oa_add_text, void*);
  // A JavaScript dialog: its id, kind (0 alert, 1 confirm, 2 prompt, 3 before unload), message, default text and
  // the page's origin; oa_wv_dialog_answer answers it.
  void (*dialog_requested)(void*, oa_page_id, uint64_t, int, const char*, const char*, const char*);
  void (*dialog_closed)(void*, oa_page_id, uint64_t);
  // A context menu asked for at x, y in the page: what is under the pointer. The shell shows its own menu.
  void (*context_menu)(void*, oa_page_id, int x, int y, const char* link, const char* link_label,
                       const char* image, const char* media, bool editable, bool selection);
} oa_wv_callbacks;

typedef struct Page {
  oa_page_id id;
  GtkWidget* window;
  WebKitWebView* view;
  WebKitUserContentManager* content;
  char* folder;  // the profile's data folder, NULL for private pages
  bool ephemeral;
  bool closed;
  bool hidden;
  bool attached;
  // The compositor on Wayland owns top-levels. GPUI hosts the page's backing image and forwards input.
  bool dirty;
  guint buttons;
  int width, height;
  double device_scale;
  // Picture in Picture: the window the page's video shows in, NULL while it shows in its holder.
  GtkWidget* pip;
  unsigned long holder;
  // The layer loads the page's source at its `view-source:` address: that one load goes through.
  bool showing_source;
  // TLS info can still belong to the previous document during a provisional load.
  bool committed;
  bool finished;
  bool ran_insecure;
  bool displayed_insecure;
  char* tls_failure;
  // Tries at putting the page into a holder the server does not know yet.
  int reparent_tries;
  bool watches_inspector;
  // The page's scripts for its document at `script_url` and its frames, and its blocker lists, which the layer
  // puts into its user content manager (shared with the pages its opener opened).
  char* script_url;
  char** scripts;
  bool* script_main;
  size_t script_count;
  char** frame_scripts;
  size_t frame_script_count;
  char** filter_names;
  size_t filter_count;
  char* find_text;
  int64_t find_count;
  int64_t find_active;
  struct Page* next;
} Page;

typedef struct Context {
  char* folder;  // NULL: the private pages' context
  WebKitWebContext* context;
  struct Context* next;
} Context;

typedef struct Prompt {
  uint64_t id;
  oa_page_id page;
  WebKitPermissionRequest* request;
  struct Prompt* next;
} Prompt;

typedef struct Dialog {
  uint64_t id;
  oa_page_id page;
  WebKitScriptDialog* dialog;
  struct Dialog* next;
} Dialog;

typedef struct Download {
  uint32_t id;
  oa_page_id page;
  WebKitDownload* download;
  char* folder;
  char* profile;
  char* path;
  char* url;
  int64_t total;
  int64_t last_bytes;
  gint64 last_time;
  int64_t speed;
  struct Download* next;
} Download;

typedef struct Filter {
  char* name;
  WebKitUserContentFilter* filter;
  struct Filter* next;
} Filter;

static oa_wv_callbacks g_callbacks;
static bool g_wayland;
static int g_state;  // 0 not tried, 1 running, -1 unavailable
static Page* g_pages;
static Context* g_contexts;
static Prompt* g_prompts;
static Dialog* g_dialogs;
// Each page's last context menu, whose items the shell's menu runs (oa_wv_context_action).
typedef struct MenuEntry {
  oa_page_id page;
  WebKitContextMenu* menu;
  struct MenuEntry* next;
} MenuEntry;
static MenuEntry* g_menus;
static Download* g_downloads;
static Filter* g_filters;
static WebKitUserContentFilterStore* g_filter_store;
static char* g_data_folder;
static oa_page_id g_next_page = 1;
static uint64_t g_next_prompt = 1;
static uint32_t g_next_download = 1;
static const uint64_t kPromptTag = 1ull << 40;
static const uint32_t kDownloadTag = 0x40000000u;

// GLib's main context on the UI thread: the descriptors and timeout of the next poll, which the helper thread runs.
static int g_wake_fd = -1;
static int g_control[2] = {-1, -1};
static pthread_mutex_t g_poll_lock = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t g_poll_ready_cond = PTHREAD_COND_INITIALIZER;
static GPollFD* g_poll_fds;
static int g_poll_count;
static int g_poll_capacity;
static int g_poll_timeout;
static bool g_poll_ready;

static char* Copy(const char* text) { return strdup(text ? text : ""); }

// OPENARC_WEBVIEW_DEBUG=1 logs the layer's steps to stderr.
static bool Debug(void) {
  static int debug = -1;
  if (debug < 0) {
    debug = getenv("OPENARC_WEBVIEW_DEBUG") != NULL;
  }
  return debug;
}

#define LOG(...)                                     \
  do {                                               \
    if (Debug()) {                                   \
      fprintf(stderr, "openarc webview: " __VA_ARGS__); \
      fputc('\n', stderr);                          \
    }                                                \
  } while (0)

static Page* FindPage(oa_page_id id) {
  for (Page* page = g_pages; page; page = page->next) {
    if (page->id == id && !page->closed) {
      return page;
    }
  }
  return NULL;
}

static Page* PageOfView(WebKitWebView* view) {
  for (Page* page = g_pages; page; page = page->next) {
    if (page->view == view && !page->closed) {
      return page;
    }
  }
  return NULL;
}

// MARK: Loading

// Chromium's browser process changes the stack protector's canary in a child it forks (`--change-stack-guard-on-fork`
// gives its children a guard of their own), and its fork handler runs in every child, also in the ones GLib forks to
// start WebKit's processes. Such a child returns through frames the parent wrote with the old canary before it
// executes the new program, and aborts ("stack smashing detected"), so WebKit's process never starts and the page
// never loads. The layer's own fork handlers, which run after Chromium's, give the child the parent's canary back.
#if defined(__x86_64__)
static uintptr_t g_parent_canary;

static void SaveCanary(void) { __asm__ volatile("mov %%fs:0x28, %0" : "=r"(g_parent_canary)); }

static void RestoreCanary(void) { __asm__ volatile("mov %0, %%fs:0x28" : : "r"(g_parent_canary) : "memory"); }
#endif

static bool Load(void) {
  if (g_state) {
    return g_state > 0;
  }
  g_state = -1;
  const char* socket = getenv("WAYLAND_DISPLAY");
  g_wayland = socket && *socket;
  if (!g_wayland && !getenv("DISPLAY")) {
    return false;
  }
  void* library = dlopen("libwebkit2gtk-4.1.so.0", RTLD_NOW | RTLD_GLOBAL);
  if (!library) {
    fprintf(stderr, "openarc webview: WebKitGTK 4.1 is not installed (%s)\n", dlerror());
    return false;
  }
  // libsoup and cairo come with WebKitGTK.
#define OA_RESOLVE(name) p_##name = (__typeof__(p_##name))dlsym(RTLD_DEFAULT, #name);
  OA_FUNCTIONS(OA_RESOLVE)
#undef OA_RESOLVE
  for (size_t index = 0; index < sizeof kRequired / sizeof *kRequired; index++) {
    if (!dlsym(RTLD_DEFAULT, kRequired[index])) {
      fprintf(stderr, "openarc webview: WebKitGTK lacks %s\n", kRequired[index]);
      return false;
    }
  }
#if defined(__x86_64__)
  pthread_atfork(SaveCanary, NULL, RestoreCanary);
#endif
  // Use the same backend as GPUI even when both display variables are set. Offscreen windows
  // have no native surface to import DMA-BUFs into.
  setenv("GDK_BACKEND", g_wayland ? "wayland" : "x11", 1);
  if (g_wayland) setenv("WEBKIT_DISABLE_DMABUF_RENDERER", "1", 1);
  if (!F(gtk_init_check)(NULL, NULL)) {
    fprintf(stderr, "openarc webview: GTK cannot open the display\n");
    return false;
  }
  // WebKitGTK's DMA-BUF renderer shares buffers with the X server through DRI3; a server without it (Xvfb, a remote
  // display) would show the pages blank, so they draw through shared memory there.
  Display* display = g_wayland ? NULL : XOpenDisplay(NULL);
  if (display) {
    int opcode = 0, event = 0, error = 0;
    if (!XQueryExtension(display, "DRI3", &opcode, &event, &error)) {
      setenv("WEBKIT_DISABLE_DMABUF_RENDERER", "1", 0);
      LOG("the X server has no DRI3: pages draw without DMA-BUF");
    }
    XCloseDisplay(display);
  }
  g_state = 1;
  return true;
}

bool oa_wv_available(void) { return Load(); }

// MARK: The main context

static void* PollThread(void* unused) {
  (void)unused;
  GPollFD* fds = NULL;
  int count = 0;
  int capacity = 0;
  int timeout = -1;
  bool have = false;
  for (;;) {
    pthread_mutex_lock(&g_poll_lock);
    while (!g_poll_ready && !have) {
      pthread_cond_wait(&g_poll_ready_cond, &g_poll_lock);
    }
    if (g_poll_ready) {
      if (capacity < g_poll_count) {
        capacity = g_poll_count;
        fds = realloc(fds, sizeof(GPollFD) * (size_t)capacity);
      }
      memcpy(fds, g_poll_fds, sizeof(GPollFD) * (size_t)g_poll_count);
      count = g_poll_count;
      timeout = g_poll_timeout;
      g_poll_ready = false;
      have = true;
    }
    pthread_mutex_unlock(&g_poll_lock);
    struct pollfd descriptors[count + 1];
    for (int index = 0; index < count; index++) {
      descriptors[index] = (struct pollfd){fds[index].fd, (short)fds[index].events, 0};
    }
    descriptors[count] = (struct pollfd){g_control[0], POLLIN, 0};
    const int ready = poll(descriptors, (nfds_t)count + 1, timeout);
    if (ready < 0) {
      continue;
    }
    if (descriptors[count].revents & POLLIN) {
      char drain[64];
      while (read(g_control[0], drain, sizeof drain) == (ssize_t)sizeof drain) {
      }
      continue;
    }
    // A descriptor turned readable or the timeout passed: the UI thread runs the context and hands a new poll.
    have = false;
    const uint64_t one = 1;
    if (write(g_wake_fd, &one, sizeof one) < 0) {
    }
  }
  return NULL;
}

// Hands the context's next poll to the helper thread.
static void PreparePoll(void) {
  GMainContext* context = F(g_main_context_default)();
  if (!F(g_main_context_acquire)(context)) {
    return;
  }
  gint priority = 0;
  const gboolean ready = F(g_main_context_prepare)(context, &priority);
  gint timeout = -1;
  pthread_mutex_lock(&g_poll_lock);
  for (;;) {
    const int count = F(g_main_context_query)(context, priority, &timeout, g_poll_fds, g_poll_capacity);
    if (count <= g_poll_capacity) {
      g_poll_count = count;
      break;
    }
    g_poll_capacity = count + 8;
    g_poll_fds = realloc(g_poll_fds, sizeof(GPollFD) * (size_t)g_poll_capacity);
  }
  g_poll_timeout = ready ? 0 : timeout;
  g_poll_ready = true;
  pthread_cond_signal(&g_poll_ready_cond);
  pthread_mutex_unlock(&g_poll_lock);
  F(g_main_context_release)(context);
  const char byte = 1;
  if (write(g_control[1], &byte, 1) < 0) {
  }
}

// Whether the launch engine's loop runs GLib's context itself: -1 not known yet.
static int g_host_iterates = -1;

int oa_wv_loop_fd(void) {
  if (!Load()) {
    return -1;
  }
  if (g_wake_fd < 0) {
    g_wake_fd = eventfd(0, EFD_NONBLOCK | EFD_CLOEXEC);
    // The first pump, from the loop's own task, tells whether the loop runs GLib's context.
    const uint64_t one = 1;
    if (write(g_wake_fd, &one, sizeof one) < 0) {
    }
  }
  return g_wake_fd;
}

// Runs what GLib's main context has ready, then hands its next poll to the helper thread; nothing where the loop
// runs GLib's context itself (Chromium's MessagePumpGlib), which a nested prepare would upset.
void oa_wv_pump(void) {
  if (g_state <= 0 || g_wake_fd < 0) {
    return;
  }
  uint64_t value;
  if (read(g_wake_fd, &value, sizeof value) < 0) {
  }
  GMainContext* context = F(g_main_context_default)();
  // Chromium's MessagePumpGlib holds the context while it runs: then it runs WebKitGTK's sources, and a pump of
  // ours beside it would upset its iterations. Before its loop starts, and on a loop that is not GLib's, the
  // helper thread polls the context and this runs it.
  if (g_host_iterates != 1 && F(g_main_context_is_owner)(context)) {
    g_host_iterates = 1;
    LOG("the launch engine's loop runs GLib's context");
  }
  if (g_host_iterates < 0) {
    g_host_iterates = 0;
    if (pipe(g_control) != 0) {
      return;
    }
    pthread_t thread;
    pthread_create(&thread, NULL, PollThread, NULL);
    pthread_detach(thread);
  }
  if (g_host_iterates) {
    return;
  }
  int turns = 0;
  while (turns < 64 && F(g_main_context_iteration)(context, FALSE)) {
    turns++;
  }
  static int pumps;
  if (++pumps % 500 == 1) {
    LOG("pump %d ran %d sources", pumps, turns);
  }
  PreparePoll();
}

typedef struct {
  void (*function)(void*);
  void* context;
} MainWork;

static gboolean RunMainWork(gpointer data) {
  MainWork* work = data;
  work->function(work->context);
  free(work);
  return G_SOURCE_REMOVE;
}

// Runs `function` on the UI thread's next turn of GLib's context, from any thread.
void oa_wv_run_on_main(void (*function)(void*), void* context) {
  MainWork* work = malloc(sizeof *work);
  work->function = function;
  work->context = context;
  F(g_idle_add_full)(G_PRIORITY_DEFAULT, RunMainWork, work, NULL);
}

// MARK: Contexts

static gboolean OnDownloadDecideDestination(WebKitDownload* download, gchar* suggested, gpointer unused);
static void OnDownloadStarted(WebKitWebContext* context, WebKitDownload* download, gpointer unused);
static void OnInternalPage(WebKitURISchemeRequest* request, gpointer unused);

static void ConnectSignal(gpointer object, const char* name, GCallback callback, gpointer data) {
  F(g_signal_connect_data)(object, name, callback, data, NULL, 0);
}

static WebKitWebContext* ContextFor(const char* folder) {
  for (Context* context = g_contexts; context; context = context->next) {
    if ((!folder && !context->folder) || (folder && context->folder && !strcmp(folder, context->folder))) {
      return context->context;
    }
  }
  WebKitWebContext* web_context;
  if (folder) {
    char data[4096];
    char cache[4096];
    snprintf(data, sizeof data, "%s/Data", folder);
    snprintf(cache, sizeof cache, "%s/Cache", folder);
    WebKitWebsiteDataManager* manager = F(webkit_website_data_manager_new)("base-data-directory", data, "base-cache-directory", cache, NULL);
    web_context = F(webkit_web_context_new_with_website_data_manager)(manager);
    F(g_object_unref)(manager);
  } else {
    web_context = F(webkit_web_context_new_ephemeral)();
  }
  F(webkit_web_context_set_cache_model)(web_context, WEBKIT_CACHE_MODEL_WEB_BROWSER);
  ConnectSignal(web_context, "download-started", G_CALLBACK(OnDownloadStarted), NULL);
  F(webkit_web_context_register_uri_scheme)(web_context, "openarc", OnInternalPage, NULL, NULL);
  F(webkit_web_context_register_uri_scheme)(web_context, "chrome", OnInternalPage, NULL, NULL);
  Context* entry = calloc(1, sizeof *entry);
  entry->folder = folder ? Copy(folder) : NULL;
  entry->context = web_context;
  entry->next = g_contexts;
  g_contexts = entry;
  return web_context;
}

static WebKitCookieManager* CookiesOf(WebKitWebContext* context) {
  return F(webkit_web_context_get_cookie_manager)(context);
}

// MARK: Internal pages

static void AddToString(void* list, const char* text) {
  char** out = list;
  free(*out);
  *out = Copy(text);
}

static void OnInternalPage(WebKitURISchemeRequest* request, gpointer unused) {
  (void)unused;
  const char* uri = F(webkit_uri_scheme_request_get_uri)(request);
  char* html = NULL;
  const int status = g_callbacks.internal_page ? g_callbacks.internal_page(g_callbacks.context, uri, AddToString, &html)
                                               : 404;
  if (status == 0) {
    GError* error = F(g_error_new_literal)(F(g_quark_from_static_string)("openarc"), 1, "taken by the app");
    F(webkit_uri_scheme_request_finish_error)(request, error);
    F(g_error_free)(error);
    free(html);
    return;
  }
  const char* body = html ? html : "";
  GBytes* bytes = F(g_bytes_new)(body, strlen(body));
  GInputStream* stream = F(g_memory_input_stream_new_from_bytes)(bytes);
  WebKitURISchemeResponse* response = F(webkit_uri_scheme_response_new)(stream, (gint64)strlen(body));
  F(webkit_uri_scheme_response_set_status)(response, (guint)status, NULL);
  F(webkit_uri_scheme_response_set_content_type)(response, "text/html; charset=utf-8");
  F(webkit_uri_scheme_request_finish_with_response)(request, response);
  F(g_object_unref)(response);
  F(g_object_unref)(stream);
  F(g_bytes_unref)(bytes);
  free(html);
}

// MARK: Pages

// `finished`: the load ended, which WebKitGTK's is-loading does not say yet while it reports the end.
static void ReportLoadingAs(Page* page, bool finished) {
  if (g_callbacks.loading_changed) {
    g_callbacks.loading_changed(g_callbacks.context, page->id, !finished && F(webkit_web_view_is_loading)(page->view),
                                F(webkit_web_view_can_go_back)(page->view),
                                F(webkit_web_view_can_go_forward)(page->view));
  }
}

static void ReportLoading(Page* page) { ReportLoadingAs(page, false); }

static void WithdrawPrompts(oa_page_id page) {
  Prompt** link = &g_prompts;
  while (*link) {
    Prompt* prompt = *link;
    if (prompt->page != page) {
      link = &prompt->next;
      continue;
    }
    *link = prompt->next;
    F(webkit_permission_request_deny)(prompt->request);
    F(g_object_unref)(prompt->request);
    if (g_callbacks.permission_withdrawn) {
      g_callbacks.permission_withdrawn(g_callbacks.context, page, prompt->id);
    }
    free(prompt);
  }
}

static char* OriginOf(const char* uri);

static void CloseDialogs(oa_page_id page) {
  Dialog** link = &g_dialogs;
  while (*link) {
    Dialog* dialog = *link;
    if (dialog->page != page) {
      link = &dialog->next;
      continue;
    }
    *link = dialog->next;
    F(webkit_script_dialog_close)(dialog->dialog);
    F(webkit_script_dialog_unref)(dialog->dialog);
    if (g_callbacks.dialog_closed) {
      g_callbacks.dialog_closed(g_callbacks.context, page, dialog->id);
    }
    free(dialog);
  }
}

static gboolean OnScriptDialog(WebKitWebView* view, WebKitScriptDialog* script_dialog, gpointer data) {
  Page* page = FindPage((oa_page_id)(uintptr_t)data);
  if (!page || !g_callbacks.dialog_requested) {
    return FALSE;
  }
  Dialog* dialog = calloc(1, sizeof *dialog);
  dialog->id = kPromptTag | g_next_prompt++;
  dialog->page = page->id;
  dialog->dialog = F(webkit_script_dialog_ref)(script_dialog);
  dialog->next = g_dialogs;
  g_dialogs = dialog;
  const WebKitScriptDialogType type = F(webkit_script_dialog_get_dialog_type)(script_dialog);
  const int kind = type == WEBKIT_SCRIPT_DIALOG_CONFIRM                 ? 1
                   : type == WEBKIT_SCRIPT_DIALOG_PROMPT                ? 2
                   : type == WEBKIT_SCRIPT_DIALOG_BEFORE_UNLOAD_CONFIRM ? 3
                                                                        : 0;
  const char* text = type == WEBKIT_SCRIPT_DIALOG_PROMPT ? F(webkit_script_dialog_prompt_get_default_text)(script_dialog) : "";
  char* origin = OriginOf(F(webkit_web_view_get_uri)(view));
  g_callbacks.dialog_requested(g_callbacks.context, page->id, dialog->id, kind,
                               F(webkit_script_dialog_get_message)(script_dialog), text ? text : "", origin);
  free(origin);
  return TRUE;
}

// Answers a dialog: OK (`accepted`) or Cancel, with a prompt's text.
void oa_wv_dialog_answer(uint64_t id, bool accepted, const char* text) {
  for (Dialog** link = &g_dialogs; *link; link = &(*link)->next) {
    Dialog* dialog = *link;
    if (dialog->id != id) {
      continue;
    }
    *link = dialog->next;
    const WebKitScriptDialogType type = F(webkit_script_dialog_get_dialog_type)(dialog->dialog);
    if (type == WEBKIT_SCRIPT_DIALOG_PROMPT) {
      F(webkit_script_dialog_prompt_set_text)(dialog->dialog, accepted ? (text ? text : "") : NULL);
    } else if (type != WEBKIT_SCRIPT_DIALOG_ALERT) {
      F(webkit_script_dialog_confirm_set_confirmed)(dialog->dialog, accepted);
    }
    F(webkit_script_dialog_close)(dialog->dialog);
    F(webkit_script_dialog_unref)(dialog->dialog);
    free(dialog);
    return;
  }
}

static void ForgetMenu(oa_page_id page) {
  for (MenuEntry** link = &g_menus; *link; link = &(*link)->next) {
    MenuEntry* entry = *link;
    if (entry->page == page) {
      *link = entry->next;
      F(g_object_unref)(entry->menu);
      free(entry);
      return;
    }
  }
}

static gboolean OnContextMenu(WebKitWebView* view, WebKitContextMenu* menu, GdkEvent* event, WebKitHitTestResult* hit,
                              gpointer data) {
  Page* page = FindPage((oa_page_id)(uintptr_t)data);
  if (!page || !g_callbacks.context_menu) {
    return FALSE;
  }
  ForgetMenu(page->id);
  MenuEntry* entry = calloc(1, sizeof *entry);
  entry->page = page->id;
  entry->menu = F(g_object_ref)(menu);
  entry->next = g_menus;
  g_menus = entry;
  int x = 0, y = 0;
  if (event && (event->type == GDK_BUTTON_PRESS || event->type == GDK_BUTTON_RELEASE)) {
    // GTK and the GPUI window can use different logical scales. Pass device pixels across the bridge.
    const int scale = F(gtk_widget_get_scale_factor)((GtkWidget*)view);
    x = (int)(event->button.x * scale);
    y = (int)(event->button.y * scale);
  }
  const bool link = F(webkit_hit_test_result_context_is_link)(hit);
  const bool image = F(webkit_hit_test_result_context_is_image)(hit);
  const bool media = F(webkit_hit_test_result_context_is_media)(hit);
  const char* link_uri = link ? F(webkit_hit_test_result_get_link_uri)(hit) : NULL;
  const char* label = link ? F(webkit_hit_test_result_get_link_label)(hit) : NULL;
  const char* image_uri = image ? F(webkit_hit_test_result_get_image_uri)(hit) : NULL;
  const char* media_uri = media ? F(webkit_hit_test_result_get_media_uri)(hit) : NULL;
  g_callbacks.context_menu(g_callbacks.context, page->id, x, y, link_uri ? link_uri : "", label ? label : "",
                           image_uri ? image_uri : "", media_uri ? media_uri : "",
                           F(webkit_hit_test_result_context_is_editable)(hit),
                           F(webkit_hit_test_result_context_is_selection)(hit));
  return TRUE;
}

// Runs the page's last context menu's item for the shell's `command` (copy_image, inspect); false when it had none.
bool oa_wv_context_action(oa_page_id id, const char* command) {
  const int action = !strcmp(command, "copy_image") ? WEBKIT_CONTEXT_MENU_ACTION_COPY_IMAGE_TO_CLIPBOARD
                     : !strcmp(command, "inspect")  ? WEBKIT_CONTEXT_MENU_ACTION_INSPECT_ELEMENT
                                                    : -1;
  for (MenuEntry* entry = g_menus; entry; entry = entry->next) {
    if (entry->page != id) {
      continue;
    }
    for (GList* item = F(webkit_context_menu_get_items)(entry->menu); item; item = item->next) {
      if ((int)F(webkit_context_menu_item_get_stock_action)(item->data) == action) {
        GAction* gaction = F(webkit_context_menu_item_get_gaction)(item->data);
        if (gaction) {
          F(g_action_activate)(gaction, NULL);
          return true;
        }
      }
    }
  }
  return false;
}

void oa_wv_page_download(oa_page_id id, const char* url) {
  Page* page = FindPage(id);
  if (page) {
    F(webkit_web_view_download_uri)(page->view, url);
  }
}

static void ResetSecurity(Page* page) {
  page->committed = page->finished = false;
  page->ran_insecure = page->displayed_insecure = false;
  free(page->tls_failure);
  page->tls_failure = NULL;
}

static void ReportSecurity(Page* page) {
  if (!g_callbacks.security_changed) {
    return;
  }
  WebKitWebView* view = page->view;
  const char* uri = F(webkit_web_view_get_uri)(view);
  bool failed = page->tls_failure && uri && !strcmp(page->tls_failure, uri);
  bool ready = page->committed && page->finished;
  WebKitWebResource* resource = ready ? F(webkit_web_view_get_main_resource)(view) : NULL;
  GTlsCertificate* certificate = NULL;
  GTlsCertificateFlags errors = 0;
  bool tls = resource && F(webkit_web_view_get_tls_info)(view, &certificate, &errors);
  g_callbacks.security_changed(g_callbacks.context, page->id, uri,
                               resource ? F(webkit_web_resource_get_uri)(resource) : NULL,
                               tls && certificate, failed || (tls && errors), ready && page->ran_insecure,
                               ready && page->displayed_insecure);
}

static gboolean OnLoadFailed(WebKitWebView* view, WebKitLoadEvent event, const char* uri, GError* error,
                             gpointer data) {
  Page* page = FindPage((oa_page_id)(uintptr_t)data);
  if (page) {
    // A TLS failure also raises load-failed. Keep its verdict through the trailing LOAD_FINISHED.
    page->committed = false;
    ReportSecurity(page);
  }
  return FALSE;
}

static gboolean OnTlsFailed(WebKitWebView* view, const char* uri, GTlsCertificate* certificate,
                            GTlsCertificateFlags errors, gpointer data) {
  Page* page = FindPage((oa_page_id)(uintptr_t)data);
  if (page) {
    ResetSecurity(page);
    page->tls_failure = uri ? strdup(uri) : NULL;
    ReportSecurity(page);
  }
  return FALSE;
}

static void OnInsecureContent(WebKitWebView* view, WebKitInsecureContentEvent event, gpointer data) {
  Page* page = FindPage((oa_page_id)(uintptr_t)data);
  if (page && page->committed) {
    page->ran_insecure |= event == WEBKIT_INSECURE_CONTENT_RUN;
    page->displayed_insecure |= event == WEBKIT_INSECURE_CONTENT_DISPLAYED;
    ReportSecurity(page);
  }
}

static void OnUri(WebKitWebView* view, GParamSpec* spec, gpointer data) {
  (void)spec;
  Page* page = FindPage((oa_page_id)(uintptr_t)data);
  if (page && g_callbacks.address_changed) {
    // notify::uri can precede LOAD_STARTED. Never read the old document's TLS info for a provisional URI.
    if (F(webkit_web_view_is_loading)(view)) {
      page->finished = false;
    }
    g_callbacks.address_changed(g_callbacks.context, page->id, F(webkit_web_view_get_uri)(view));
    ReportSecurity(page);
  }
}

static void OnTitle(WebKitWebView* view, GParamSpec* spec, gpointer data) {
  (void)spec;
  Page* page = FindPage((oa_page_id)(uintptr_t)data);
  const char* title = F(webkit_web_view_get_title)(view);
  if (page && g_callbacks.title_changed) {
    g_callbacks.title_changed(g_callbacks.context, page->id, title ? title : "");
  }
}

static void OnLoadChanged(WebKitWebView* view, WebKitLoadEvent event, gpointer data) {
  Page* page = FindPage((oa_page_id)(uintptr_t)data);
  LOG("page %llu load event %d", (unsigned long long)(uintptr_t)data, (int)event);
  if (!page) {
    return;
  }
  if (event == WEBKIT_LOAD_STARTED || event == WEBKIT_LOAD_REDIRECTED) {
    ResetSecurity(page);
    ReportSecurity(page);
    if (g_callbacks.navigation_started) {
      g_callbacks.navigation_started(g_callbacks.context, page->id, F(webkit_web_view_get_uri)(view));
    }
  }
  if (event == WEBKIT_LOAD_COMMITTED) {
    page->committed = true;
    page->showing_source = false;
    // A new document: the old one's prompts go, as Chrome withdraws them.
    WithdrawPrompts(page->id);
    CloseDialogs(page->id);
  }
  if (event == WEBKIT_LOAD_FINISHED) {
    page->finished = true;
    ReportSecurity(page);
  }
  ReportLoadingAs(page, event == WEBKIT_LOAD_FINISHED);
  if (event == WEBKIT_LOAD_FINISHED && g_callbacks.load_finished) {
    g_callbacks.load_finished(g_callbacks.context, page->id);
  }
}

static void OnBackForward(WebKitBackForwardList* list, WebKitBackForwardListItem* added, gpointer removed,
                          gpointer data) {
  (void)list;
  (void)added;
  (void)removed;
  Page* page = FindPage((oa_page_id)(uintptr_t)data);
  if (page) {
    ReportLoading(page);
  }
}

static bool IsWebScheme(const char* uri) {
  static const char* const schemes[] = {"http:", "https:", "about:", "blob:", "data:", "file:", "javascript:",
                                        "openarc:", "chrome:", "view-source:"};
  for (size_t index = 0; index < sizeof schemes / sizeof *schemes; index++) {
    if (!strncasecmp(uri, schemes[index], strlen(schemes[index]))) {
      return true;
    }
  }
  return false;
}

static void ShowSource(Page* page, const char* address);

// GTK 4.1 does not identify the source frame of a navigation action. In an isolated
// world, remember only a real link click in the top document. Read it once from
// the exact WebView that requested the navigation, even if it shares its manager.
static const char kShareWorld[] = "OpenArcShareLinks";
static const char kShareClick[] =
    "(() => { let click;"
    "addEventListener('click', e => {"
    "  if (!e.isTrusted) return;"
    "  const a = e.composedPath().find(n => n instanceof HTMLAnchorElement);"
    "  const target = a?.getAttribute('target') ?? document.querySelector('base[target]')?.target ?? '';"
    "  click = a && a.href.toLowerCase().startsWith('openarc://share/')"
    "    && ['', '_self', '_top', '_parent'].includes(target.toLowerCase()) ? {e, href:a.href} : null;"
    "}, true);"
    "globalThis.takeShare = () => { const c = click; click = null;"
    "  return c && !c.e.defaultPrevented && navigator.userActivation.isActive ? c.href : ''; };"
    "})();";

typedef struct {
  oa_page_id page;
  WebKitPolicyDecision* decision;
} ShareClick;

static void OnShareClick(GObject* source, GAsyncResult* result, gpointer data) {
  ShareClick* click = data;
  WebKitWebView* view = (WebKitWebView*)source;
  JSCValue* value = F(webkit_web_view_evaluate_javascript_finish)(view, result, NULL);
  char* href = value ? F(jsc_value_to_string)(value) : NULL;
  Page* page = FindPage(click->page);
  WebKitNavigationAction* action =
      F(webkit_navigation_policy_decision_get_navigation_action)((WebKitNavigationPolicyDecision*)click->decision);
  const char* uri = F(webkit_uri_request_get_uri)(F(webkit_navigation_action_get_request)(action));
  if (page && page->view == view && !page->ephemeral && !page->closed && href && uri && !strcmp(href, uri) &&
      g_callbacks.app_link) {
    g_callbacks.app_link(page->id, uri);
  }
  // A share URL is an instruction to the shell, never a document to load.
  F(webkit_policy_decision_ignore)(click->decision);
  if (value) {
    F(g_object_unref)(value);
  }
  F(g_free)(href);
  F(g_object_unref)(click->decision);
  free(click);
}

static gboolean OnDecidePolicy(WebKitWebView* view, WebKitPolicyDecision* decision, WebKitPolicyDecisionType type,
                               gpointer data) {
  Page* page = FindPage((oa_page_id)(uintptr_t)data);
  if (!page) {
    return FALSE;
  }
  if (type == WEBKIT_POLICY_DECISION_TYPE_RESPONSE) {
    WebKitResponsePolicyDecision* response = (WebKitResponsePolicyDecision*)decision;
    if (!F(webkit_response_policy_decision_is_mime_type_supported)(response) &&
        F(webkit_response_policy_decision_is_main_frame_main_resource)(response)) {
      F(webkit_policy_decision_download)(decision);
      return TRUE;
    }
    return FALSE;
  }
  WebKitNavigationAction* action =
      F(webkit_navigation_policy_decision_get_navigation_action)((WebKitNavigationPolicyDecision*)decision);
  const char* uri = F(webkit_uri_request_get_uri)(F(webkit_navigation_action_get_request)(action));
  if (!uri) {
    return FALSE;
  }
  if (!strncasecmp(uri, "openarc://share/", 16)) {
    if (type != WEBKIT_POLICY_DECISION_TYPE_NAVIGATION_ACTION || page->ephemeral ||
        F(webkit_navigation_action_get_navigation_type)(action) != WEBKIT_NAVIGATION_TYPE_LINK_CLICKED ||
        !F(webkit_navigation_action_is_user_gesture)(action)) {
      F(webkit_policy_decision_ignore)(decision);
      return TRUE;
    }
    ShareClick* click = malloc(sizeof(*click));
    if (!click) {
      F(webkit_policy_decision_ignore)(decision);
      return TRUE;
    }
    click->page = page->id;
    click->decision = F(g_object_ref)(decision);
    F(webkit_web_view_evaluate_javascript)(view, "globalThis.takeShare?.()", -1, kShareWorld, NULL, NULL,
                                          OnShareClick, click);
    return TRUE;
  }
  if (!strncasecmp(uri, "view-source:", 12)) {
    if (page->showing_source) {
      return FALSE;
    }
    F(webkit_policy_decision_ignore)(decision);
    if (type == WEBKIT_POLICY_DECISION_TYPE_NAVIGATION_ACTION) {
      ShowSource(page, uri);
    }
    return TRUE;
  }
  if (!IsWebScheme(uri)) {
    // Another app's link, such as mailto: or an app's own scheme.
    if (!g_callbacks.app_link || !g_callbacks.app_link(page->id, uri)) {
      F(g_app_info_launch_default_for_uri)(uri, NULL, NULL);
    }
    F(webkit_policy_decision_ignore)(decision);
    return TRUE;
  }
  if (type == WEBKIT_POLICY_DECISION_TYPE_NEW_WINDOW_ACTION) {
    return FALSE;  // `create` makes the page.
  }
  if (g_callbacks.frame_navigation && (!strncasecmp(uri, "http:", 5) || !strncasecmp(uri, "https:", 6))) {
    g_callbacks.frame_navigation(g_callbacks.context, page->id, uri);
  }
  // A Control- or middle click opens a tab.
  const guint modifiers = F(webkit_navigation_action_get_modifiers)(action);
  const guint button = F(webkit_navigation_action_get_mouse_button)(action);
  if (F(webkit_navigation_action_get_navigation_type)(action) == WEBKIT_NAVIGATION_TYPE_LINK_CLICKED &&
      ((modifiers & GDK_CONTROL_MASK) || button == 2) && F(webkit_web_view_get_uri)(view)) {
    if (g_callbacks.open_requested) {
      g_callbacks.open_requested(g_callbacks.context, page->id, uri, (modifiers & GDK_SHIFT_MASK) != 0);
    }
    F(webkit_policy_decision_ignore)(decision);
    return TRUE;
  }
  return FALSE;
}

static GtkWidget* OnCreate(WebKitWebView* view, WebKitNavigationAction* action, gpointer data);
static gboolean OnPrintRequested(WebKitWebView* view, WebKitPrintOperation* operation, gpointer data);
void oa_wv_page_close(oa_page_id id);

static void OnReadyToShow(WebKitWebView* view, gpointer data) {
  (void)view;
  (void)data;
}

static void OnClose(WebKitWebView* view, gpointer data) {
  (void)view;
  Page* page = FindPage((oa_page_id)(uintptr_t)data);
  if (page) {
    // `window.close()`: the page goes, and the shell closes its tab.
    oa_wv_page_close(page->id);
  }
}

static char* OriginOf(const char* uri) {
  if (!uri) {
    return Copy("");
  }
  WebKitSecurityOrigin* origin = F(webkit_security_origin_new_for_uri)(uri);
  gchar* text = origin ? F(webkit_security_origin_to_string)(origin) : NULL;
  char* copy = Copy(text ? text : uri);
  if (text) {
    F(g_free)(text);
  }
  if (origin) {
    F(webkit_security_origin_unref)(origin);
  }
  return copy;
}

static gboolean IsInstance(gpointer object, GType type) {
  // g_type_check_instance_is_a without linking GObject: the object's class names its type.
  GTypeInstance* instance = object;
  return instance && instance->g_class && instance->g_class->g_type == type;
}

static gboolean OnPermission(WebKitWebView* view, WebKitPermissionRequest* request, gpointer data) {
  Page* page = FindPage((oa_page_id)(uintptr_t)data);
  if (!page) {
    return FALSE;
  }
  const char* kinds = NULL;
  if (IsInstance(request, F(webkit_user_media_permission_request_get_type)())) {
    WebKitUserMediaPermissionRequest* media = (WebKitUserMediaPermissionRequest*)request;
    // A display request must never be answered as a camera or microphone request.
    if (!F(webkit_user_media_permission_is_for_display_device) ||
        F(webkit_user_media_permission_is_for_display_device)(media)) {
      F(webkit_permission_request_deny)(request);
      return TRUE;
    }
    const bool audio = F(webkit_user_media_permission_is_for_audio_device)(media);
    const bool video = F(webkit_user_media_permission_is_for_video_device)(media);
    kinds = audio && video ? "camera,microphone" : video ? "camera" : audio ? "microphone" : NULL;
  } else if (IsInstance(request, F(webkit_geolocation_permission_request_get_type)())) {
    kinds = "location";
  }
  if (!kinds || !g_callbacks.permission_requested) {
    // Notifications and the rest: WebKitGTK's pages are refused them, as the Mac's WebKit pages are.
    F(webkit_permission_request_deny)(request);
    return TRUE;
  }
  Prompt* prompt = calloc(1, sizeof *prompt);
  prompt->id = kPromptTag | g_next_prompt++;
  prompt->page = page->id;
  prompt->request = F(g_object_ref)(request);
  prompt->next = g_prompts;
  g_prompts = prompt;
  char* origin = OriginOf(F(webkit_web_view_get_uri)(view));
  g_callbacks.permission_requested(g_callbacks.context, page->id, prompt->id, origin, kinds);
  free(origin);
  return TRUE;
}

void oa_wv_permission_answer(uint64_t id, int answer) {
  for (Prompt** link = &g_prompts; *link; link = &(*link)->next) {
    Prompt* prompt = *link;
    if (prompt->id != id) {
      continue;
    }
    *link = prompt->next;
    if (answer == 1) {
      F(webkit_permission_request_allow)(prompt->request);
    } else {
      F(webkit_permission_request_deny)(prompt->request);
    }
    F(g_object_unref)(prompt->request);
    free(prompt);
    return;
  }
}

static void OnMouseTarget(WebKitWebView* view, WebKitHitTestResult* hit, guint modifiers, gpointer data) {
  (void)view;
  (void)modifiers;
  Page* page = FindPage((oa_page_id)(uintptr_t)data);
  if (!page || !g_callbacks.status_changed) {
    return;
  }
  const char* link = F(webkit_hit_test_result_context_is_link)(hit) ? F(webkit_hit_test_result_get_link_uri)(hit) : "";
  g_callbacks.status_changed(g_callbacks.context, page->id, link ? link : "");
}

static bool MessageIsFor(Page* page, JSCValue* value);

static void OnScriptMessage(WebKitUserContentManager* manager, WebKitJavascriptResult* result, gpointer data) {
  (void)manager;
  Page* page = FindPage((oa_page_id)(uintptr_t)data);
  if (!page || !g_callbacks.script_message) {
    return;
  }
  JSCValue* value = F(webkit_javascript_result_get_js_value)(result);
  if (!MessageIsFor(page, value)) {
    return;
  }
  char* json = value ? F(jsc_value_to_json)(value, 0) : NULL;
  if (json) {
    g_callbacks.script_message(g_callbacks.context, page->id, json);
    F(g_free)(json);
  }
}

static gboolean OnFocusIn(GtkWidget* widget, GdkEvent* event, gpointer data) {
  (void)widget;
  (void)event;
  Page* page = FindPage((oa_page_id)(uintptr_t)data);
  if (page && g_callbacks.page_focused) {
    g_callbacks.page_focused(g_callbacks.context, page->id);
  }
  return FALSE;
}

// The Windows virtual-key code of a GDK key, as the shell numbers reserved keys.
static int VirtualKey(guint keyval) {
  if (keyval >= GDK_KEY_a && keyval <= GDK_KEY_z) {
    return (int)(keyval - GDK_KEY_a) + 'A';
  }
  if (keyval >= GDK_KEY_A && keyval <= GDK_KEY_Z) {
    return (int)(keyval - GDK_KEY_A) + 'A';
  }
  if (keyval >= GDK_KEY_0 && keyval <= GDK_KEY_9) {
    return (int)(keyval - GDK_KEY_0) + '0';
  }
  if (keyval >= GDK_KEY_F1 && keyval <= GDK_KEY_F24) {
    return (int)(keyval - GDK_KEY_F1) + 0x70;
  }
  switch (keyval) {
    case GDK_KEY_Tab:
    case GDK_KEY_ISO_Left_Tab:
      return 0x09;
    case GDK_KEY_Return:
      return 0x0D;
    case GDK_KEY_Escape:
      return 0x1B;
    case GDK_KEY_space:
      return 0x20;
    case GDK_KEY_Page_Up:
      return 0x21;
    case GDK_KEY_Page_Down:
      return 0x22;
    case GDK_KEY_End:
      return 0x23;
    case GDK_KEY_Home:
      return 0x24;
    case GDK_KEY_Left:
      return 0x25;
    case GDK_KEY_Up:
      return 0x26;
    case GDK_KEY_Right:
      return 0x27;
    case GDK_KEY_Down:
      return 0x28;
    case GDK_KEY_Delete:
      return 0x2E;
    case GDK_KEY_BackSpace:
      return 0x08;
    case GDK_KEY_comma:
    case GDK_KEY_less:
      return 0xBC;
    case GDK_KEY_period:
    case GDK_KEY_greater:
      return 0xBE;
    case GDK_KEY_minus:
    case GDK_KEY_underscore:
      return 0xBD;
    case GDK_KEY_equal:
    case GDK_KEY_plus:
      return 0xBB;
    case GDK_KEY_bracketleft:
    case GDK_KEY_braceleft:
      return 0xDB;
    case GDK_KEY_bracketright:
    case GDK_KEY_braceright:
      return 0xDD;
    case GDK_KEY_slash:
    case GDK_KEY_question:
      return 0xBF;
    case GDK_KEY_backslash:
    case GDK_KEY_bar:
      return 0xDC;
    case GDK_KEY_semicolon:
    case GDK_KEY_colon:
      return 0xBA;
    case GDK_KEY_apostrophe:
    case GDK_KEY_quotedbl:
      return 0xDE;
    case GDK_KEY_grave:
    case GDK_KEY_asciitilde:
      return 0xC0;
    default:
      return 0;
  }
}

static gboolean DispatchKey(GdkEventKey* event, gpointer data, bool after) {
  // Do not turn an AltGr or alternate-layout key into a browser shortcut.
  if (event->state & (GDK_MOD3_MASK | GDK_MOD5_MASK | GDK_HYPER_MASK | GDK_META_MASK)) {
    return FALSE;
  }
  Page* page = FindPage((oa_page_id)(uintptr_t)data);
  if (!page || !g_callbacks.reserved_key) {
    return FALSE;
  }
  // The shell binds Shift+2, not Shift+@. Resolve shifted number keys in the
  // current layout without changing the event WebKit receives for ordinary text.
  guint keyval = event->keyval;
  if (!g_wayland && (event->state & GDK_SHIFT_MASK) && event->window && event->hardware_keycode) {
    Display* display = F(gdk_x11_display_get_xdisplay)(F(gdk_window_get_display)(event->window));
    const KeySym base = XkbKeycodeToKeysym(display, event->hardware_keycode, event->group, 0);
    if (base >= GDK_KEY_0 && base <= GDK_KEY_9) keyval = (guint)base;
  }
  const int code = VirtualKey(keyval);
  if (!code) {
    return FALSE;
  }
  unsigned modifiers = 0;
  if (event->state & GDK_SHIFT_MASK) modifiers |= 1;
  if (event->state & GDK_CONTROL_MASK) modifiers |= 2;
  if (event->state & GDK_MOD1_MASK) modifiers |= 4;
  if (event->state & (GDK_SUPER_MASK | GDK_MOD4_MASK)) modifiers |= 8;
  return g_callbacks.reserved_key(g_callbacks.context, page->id, code, modifiers, after) >= 0;
}

static gboolean OnKeyPress(GtkWidget* widget, GdkEventKey* event, gpointer data) {
  (void)widget;
  return DispatchKey(event, data, false);
}

// GtkWindow propagates the key to the focused WebKit view in its default handler.
// An after-handler runs only when the page left the key unhandled.
static gboolean OnUnhandledKey(GtkWidget* widget, GdkEventKey* event, gpointer data) {
  (void)widget;
  return DispatchKey(event, data, true);
}

static gboolean OnButtonPress(GtkWidget* widget, GdkEvent* event, gpointer data) {
  (void)event;
  Page* page = FindPage((oa_page_id)(uintptr_t)data);
  if (!page) {
    return FALSE;
  }
  // No window manager focuses a window inside another app's window: the page takes the keyboard itself.
  GdkWindow* window = F(gtk_widget_get_window)(page->window);
  if (window && !g_wayland) {
    Display* display = F(gdk_x11_display_get_xdisplay)(F(gdk_window_get_display)(window));
    XSetInputFocus(display, F(gdk_x11_window_get_xid)(window), RevertToParent, CurrentTime);
    XFlush(display);
  }
  F(gtk_widget_grab_focus)(widget);
  return FALSE;
}

static gboolean OnWebProcessTerminated(WebKitWebView* view, WebKitWebProcessTerminationReason reason, gpointer data) {
  (void)reason;
  Page* page = FindPage((oa_page_id)(uintptr_t)data);
  if (page) {
    ResetSecurity(page);
    ReportSecurity(page);
    F(webkit_web_view_reload)(view);
  }
  return FALSE;
}

// GtkOffscreenWindow has no compositor surface of its own. Its backing image
// stays valid until the next trip through GTK. Copy it only after a repaint.
static gboolean OnDamage(GtkWidget* widget, GdkEventExpose* event, gpointer data) {
  Page* page = FindPage((oa_page_id)(uintptr_t)data);
  if (page) page->dirty = true;
  return FALSE;
}

const uint8_t* oa_wv_page_frame(oa_page_id id, int* width, int* height) {
  Page* page = FindPage(id);
  if (!g_wayland || !page || !page->dirty || !page->attached || page->hidden || page->pip) return NULL;
  cairo_surface_t* surface = F(gtk_offscreen_window_get_surface)((GtkOffscreenWindow*)page->window);
  if (!surface || F(cairo_surface_get_type)(surface) != CAIRO_SURFACE_TYPE_IMAGE ||
      F(cairo_image_surface_get_format)(surface) != CAIRO_FORMAT_ARGB32) return NULL;
  *width = F(cairo_image_surface_get_width)(surface);
  *height = F(cairo_image_surface_get_height)(surface);
  if (*width <= 0 || *height <= 0 || F(cairo_image_surface_get_stride)(surface) != *width * 4) return NULL;
  F(cairo_surface_flush)(surface);
  page->dirty = false;
  return F(cairo_image_surface_get_data)(surface);
}

static guint KeySymbol(int code, const char* text, bool shift) {
  if (text && *text && (unsigned char)*text >= 32 && *text != 127)
    return F(gdk_unicode_to_keyval)(F(g_utf8_get_char)(text));
  if (code >= 'A' && code <= 'Z') return shift ? code : code + 'a' - 'A';
  if (code >= '0' && code <= '9') return code;
  if (code >= 0x70 && code <= 0x87) return GDK_KEY_F1 + code - 0x70;
  switch (code) {
    case 0x08: return GDK_KEY_BackSpace;
    case 0x09: return shift ? GDK_KEY_ISO_Left_Tab : GDK_KEY_Tab;
    case 0x0D: return GDK_KEY_Return;
    case 0x1B: return GDK_KEY_Escape;
    case 0x20: return GDK_KEY_space;
    case 0x21: return GDK_KEY_Page_Up;
    case 0x22: return GDK_KEY_Page_Down;
    case 0x23: return GDK_KEY_End;
    case 0x24: return GDK_KEY_Home;
    case 0x25: return GDK_KEY_Left;
    case 0x26: return GDK_KEY_Up;
    case 0x27: return GDK_KEY_Right;
    case 0x28: return GDK_KEY_Down;
    case 0x2D: return GDK_KEY_Insert;
    case 0x2E: return GDK_KEY_Delete;
    case 0xBA: return GDK_KEY_semicolon;
    case 0xBB: return GDK_KEY_equal;
    case 0xBC: return GDK_KEY_comma;
    case 0xBD: return GDK_KEY_minus;
    case 0xBE: return GDK_KEY_period;
    case 0xBF: return GDK_KEY_slash;
    case 0xC0: return GDK_KEY_grave;
    case 0xDB: return GDK_KEY_bracketleft;
    case 0xDC: return GDK_KEY_backslash;
    case 0xDD: return GDK_KEY_bracketright;
    case 0xDE: return GDK_KEY_apostrophe;
    default: return GDK_KEY_VoidSymbol;
  }
}

static void OffscreenFocus(Page* page, bool focus) {
  GtkWidget* view = (GtkWidget*)page->view;
  if (!F(gtk_widget_get_realized)(view)) return;
  if (focus) F(gtk_widget_grab_focus)(view);
  if (F(gtk_widget_has_focus)(view) == focus) return;
  GdkEvent* e = F(gdk_event_new)(GDK_FOCUS_CHANGE);
  e->any.window = F(g_object_ref)(F(gtk_widget_get_window)(view));
  e->focus_change.in = focus;
  F(gtk_widget_send_focus_change)(view, e);
  F(gdk_event_free)(e);
}

// A GtkOffscreenWindow never receives a compositor keyboard serial, so GTK's clipboard
// can hold the result of Copy without notifying the Wayland client that owns the window.
// Observe just the local selection, and only while a user-initiated Copy or Cut is in flight.
static void (*g_clipboard_sink)(const char*);
static char* g_before_copy;
static gint64 g_copy_deadline;
static guint g_copy_timer;

void oa_wv_set_clipboard_sink(void (*sink)(const char*)) {
  g_clipboard_sink = sink;
}

static char* LocalClipboardText(void) {
  if (!F(gdk_selection_owner_get)(GDK_SELECTION_CLIPBOARD)) return NULL;
  return F(gtk_clipboard_wait_for_text)(F(gtk_clipboard_get)(GDK_SELECTION_CLIPBOARD));
}

static gboolean CheckCopy(gpointer unused) {
  char* text = g_copy_deadline ? LocalClipboardText() : NULL;
  bool changed = text && (!g_before_copy || strcmp(text, g_before_copy));
  if (!changed && F(g_get_monotonic_time)() < g_copy_deadline) {
    F(g_free)(text);
    return G_SOURCE_CONTINUE;
  }
  F(g_free)(g_before_copy);
  g_before_copy = NULL;
  g_copy_timer = 0;
  g_copy_deadline = 0;
  if (changed && g_clipboard_sink) g_clipboard_sink(text);
  F(g_free)(text);
  return G_SOURCE_REMOVE;
}

static void BeginCopy(void) {
  if (!g_wayland || !g_clipboard_sink) return;
  F(g_free)(g_before_copy);
  g_before_copy = LocalClipboardText();
  g_copy_deadline = F(g_get_monotonic_time)() + 500000;
  if (!g_copy_timer) g_copy_timer = F(g_timeout_add)(16, CheckCopy, NULL);
}

void oa_wv_page_input(oa_page_id id, int kind, float x, float y, float dx, float dy, int button, int clicks,
                      int modifiers, int key_code, const char* text) {
  Page* page = FindPage(id);
  if (!g_wayland || !page || !page->attached || page->hidden || page->pip) return;
  GtkWidget* view = (GtkWidget*)page->view;
  GdkWindow* window = F(gtk_widget_get_window)(view);
  if (!window) return;
  if (kind == 8) {
    // The shell imports its clipboard only when the user requests Paste, never on focus.
    g_copy_deadline = 0;
    F(gtk_clipboard_set_text)(F(gtk_clipboard_get)(GDK_SELECTION_CLIPBOARD), text, -1);
    return;
  }
  if (kind == 5 && ((modifiers == 2 && (key_code == 'C' || key_code == 'X' || key_code == 0x2D)) ||
                    (modifiers == 1 && key_code == 0x2E))) BeginCopy();
  if (kind == 7) {
    if (*text) F(webkit_web_view_execute_editing_command_with_argument)(page->view, "InsertText", text);
    return;
  }
  static const GdkEventType types[] = {GDK_MOTION_NOTIFY, GDK_BUTTON_PRESS, GDK_BUTTON_RELEASE, GDK_LEAVE_NOTIFY,
                                       GDK_SCROLL, GDK_KEY_PRESS, GDK_KEY_RELEASE};
  if (kind < 0 || kind >= (int)G_N_ELEMENTS(types)) return;
  if (kind == 1) OffscreenFocus(page, true);
  GdkDisplay* display = F(gdk_window_get_display)(window);
  GdkSeat* seat = F(gdk_display_get_default_seat)(display);
  GdkEvent* e = F(gdk_event_new)(types[kind]);
  e->any.window = F(g_object_ref)(window);
  e->any.send_event = TRUE;
  GdkDevice* device = seat ? (kind >= 5 ? F(gdk_seat_get_keyboard)(seat) : F(gdk_seat_get_pointer)(seat)) : NULL;
  if (device) F(gdk_event_set_device)(e, device);
  guint state = page->buttons;
  if (modifiers & 1) state |= GDK_SHIFT_MASK;
  if (modifiers & 2) state |= GDK_CONTROL_MASK;
  if (modifiers & 4) state |= GDK_MOD1_MASK;
  if (modifiers & 8) state |= GDK_SUPER_MASK;
  guint32 time = F(g_get_monotonic_time)() / 1000;
  const int scale = F(gtk_widget_get_scale_factor)(view);
  x /= scale;
  y /= scale;
  if (kind == 0) {
    e->motion.time = time;
    e->motion.state = state;
    e->motion.x = e->motion.x_root = x;
    e->motion.y = e->motion.y_root = y;
  } else if (kind == 1 || kind == 2) {
    e->button.time = time;
    e->button.button = button;
    e->button.state = state;
    e->button.x = e->button.x_root = x;
    e->button.y = e->button.y_root = y;
    if (button >= 1 && button <= 3) {
      guint mask = GDK_BUTTON1_MASK << (button - 1);
      if (kind == 1) page->buttons |= mask;
      else page->buttons &= ~mask;
    }
    if (kind == 1 && clicks > 1) e->type = clicks == 2 ? GDK_2BUTTON_PRESS : GDK_3BUTTON_PRESS;
  } else if (kind == 3) {
    page->buttons = 0;
    e->crossing.time = time;
    e->crossing.state = state;
    e->crossing.x = e->crossing.x_root = x;
    e->crossing.y = e->crossing.y_root = y;
    e->crossing.mode = GDK_CROSSING_NORMAL;
    e->crossing.detail = GDK_NOTIFY_NONLINEAR;
  } else if (kind == 4) {
    e->scroll.time = time;
    e->scroll.state = state;
    e->scroll.x = e->scroll.x_root = x;
    e->scroll.y = e->scroll.y_root = y;
    e->scroll.direction = GDK_SCROLL_SMOOTH;
    // WebKitGTK treats a smooth-scroll unit as one 40-pixel wheel step.
    e->scroll.delta_x = -dx / (40. * scale);
    e->scroll.delta_y = -dy / (40. * scale);
  } else {
    e->key.time = time;
    e->key.state = state;
    e->key.keyval = KeySymbol(key_code, text, modifiers & 1);
    e->key.string = F(g_strdup)(text);
    e->key.length = strlen(text);
    GdkKeymap* map = F(gdk_keymap_get_for_display)(display);
    GdkKeymapKey* keys = NULL;
    gint count = 0;
    if (map && F(gdk_keymap_get_entries_for_keyval)(map, e->key.keyval, &keys, &count)) {
      e->key.hardware_keycode = keys[0].keycode;
      e->key.group = keys[0].group;
      F(g_free)(keys);
    }
  }
  F(gtk_widget_event)(view, e);
  F(gdk_event_free)(e);
}


static void SetUp(Page* page) {
  WebKitWebView* view = page->view;
  gpointer data = (gpointer)(uintptr_t)page->id;
  WebKitSettings* settings = F(webkit_web_view_get_settings)(view);
  F(webkit_settings_set_enable_developer_extras)(settings, TRUE);
  F(webkit_settings_set_javascript_can_open_windows_automatically)(settings, FALSE);
  F(webkit_settings_set_enable_fullscreen)(settings, TRUE);
  F(webkit_settings_set_media_playback_requires_user_gesture)(settings, FALSE);
  if (p_webkit_settings_set_enable_media_stream) F(webkit_settings_set_enable_media_stream)(settings, TRUE);
  if (p_webkit_settings_set_enable_webrtc) F(webkit_settings_set_enable_webrtc)(settings, TRUE);
  if (p_webkit_settings_set_enable_encrypted_media) F(webkit_settings_set_enable_encrypted_media)(settings, TRUE);
  ConnectSignal(view, "notify::uri", G_CALLBACK(OnUri), data);
  ConnectSignal(view, "notify::title", G_CALLBACK(OnTitle), data);
  ConnectSignal(view, "load-changed", G_CALLBACK(OnLoadChanged), data);
  ConnectSignal(view, "load-failed", G_CALLBACK(OnLoadFailed), data);
  ConnectSignal(view, "load-failed-with-tls-errors", G_CALLBACK(OnTlsFailed), data);
  ConnectSignal(view, "insecure-content-detected", G_CALLBACK(OnInsecureContent), data);
  ConnectSignal(F(webkit_web_view_get_back_forward_list)(view), "changed", G_CALLBACK(OnBackForward), data);
  ConnectSignal(view, "decide-policy", G_CALLBACK(OnDecidePolicy), data);
  ConnectSignal(view, "create", G_CALLBACK(OnCreate), data);
  ConnectSignal(view, "ready-to-show", G_CALLBACK(OnReadyToShow), data);
  ConnectSignal(view, "close", G_CALLBACK(OnClose), data);
  ConnectSignal(view, "permission-request", G_CALLBACK(OnPermission), data);
  ConnectSignal(view, "mouse-target-changed", G_CALLBACK(OnMouseTarget), data);
  ConnectSignal(view, "focus-in-event", G_CALLBACK(OnFocusIn), data);
  ConnectSignal(view, "button-press-event", G_CALLBACK(OnButtonPress), data);
  ConnectSignal(view, "web-process-terminated", G_CALLBACK(OnWebProcessTerminated), data);
  ConnectSignal(view, "script-dialog", G_CALLBACK(OnScriptDialog), data);
  ConnectSignal(view, "context-menu", G_CALLBACK(OnContextMenu), data);
  ConnectSignal(view, "print", G_CALLBACK(OnPrintRequested), data);
  ConnectSignal(page->content, "script-message-received::openArc", G_CALLBACK(OnScriptMessage), data);
  F(webkit_user_content_manager_register_script_message_handler)(page->content, "openArc");
  page->device_scale = 1;
  page->window = g_wayland ? F(gtk_offscreen_window_new)() : F(gtk_window_new)(GTK_WINDOW_POPUP);
  if (g_wayland) ConnectSignal(page->window, "damage-event", G_CALLBACK(OnDamage), data);
  ConnectSignal(page->window, "key-press-event", G_CALLBACK(OnKeyPress), data);
  F(g_signal_connect_data)(page->window, "key-press-event", G_CALLBACK(OnUnhandledKey), data, NULL, G_CONNECT_AFTER);
  F(gtk_container_add)((GtkContainer*)page->window, (GtkWidget*)view);
  if (g_wayland) {
    page->width = 800;
    page->height = 600;
    F(gtk_widget_set_size_request)((GtkWidget*)view, page->width, page->height);
  } else {
    F(gtk_window_resize)((GtkWindow*)page->window, 800, 600);
  }
  F(gtk_widget_realize)(page->window);
}

static void Reparent(Page* page, unsigned long holder);

static gboolean RetryReparent(gpointer data) {
  Page* page = FindPage((oa_page_id)(uintptr_t)data);
  if (page && page->holder && !page->attached && !page->pip) {
    Reparent(page, page->holder);
  }
  return G_SOURCE_REMOVE;
}

// Puts the page's window into the X11 window `holder`. The shell makes holders on an X connection of its own, and
// the server may take this connection's request before that one's to make the holder: the page then stays out of
// sight and tries again shortly, rather than showing on the screen's corner.
static void Reparent(Page* page, unsigned long holder) {
  if (g_wayland) {
    page->attached = true;
    page->dirty = true;
    if (!page->hidden) F(gtk_widget_show_all)(page->window);
    return;
  }
  GdkWindow* window = F(gtk_widget_get_window)(page->window);
  if (!window || !holder) {
    return;
  }
  GdkDisplay* gdk_display = F(gdk_window_get_display)(window);
  Display* display = F(gdk_x11_display_get_xdisplay)(gdk_display);
  const Window own = F(gdk_x11_window_get_xid)(window);
  F(gdk_x11_display_error_trap_push)(gdk_display);
  XReparentWindow(display, own, (Window)holder, 0, 0);
  XSync(display, False);
  Window root = 0, parent = 0, *children = NULL;
  unsigned int count = 0;
  XQueryTree(display, own, &root, &parent, &children, &count);
  if (children) {
    XFree(children);
  }
  F(gdk_x11_display_error_trap_pop_ignored)(gdk_display);
  page->holder = holder;
  page->attached = parent == (Window)holder;
  if (!page->attached) {
    LOG("page %llu waits for its holder %lx", (unsigned long long)page->id, holder);
    if (page->reparent_tries++ < 80) {
      F(g_timeout_add)(25, RetryReparent, (gpointer)(uintptr_t)page->id);
    }
    return;
  }
  page->reparent_tries = 0;
  if (!page->hidden) {
    F(gtk_widget_show_all)(page->window);
  }
}

static Page* NewPage(WebKitWebView* view, WebKitUserContentManager* content, const char* folder, bool ephemeral) {
  Page* page = calloc(1, sizeof *page);
  page->id = g_next_page++;
  page->view = view;
  page->content = content;
  page->folder = folder ? Copy(folder) : NULL;
  page->ephemeral = ephemeral;
  page->next = g_pages;
  g_pages = page;
  SetUp(page);
  return page;
}

static WebKitWebView* NewView(WebKitWebContext* context, WebKitUserContentManager* content, WebKitWebView* related) {
  if (related) {
    return (WebKitWebView*)F(g_object_new)(F(webkit_web_view_get_type)(), "related-view", related,
                                           "user-content-manager", content, NULL);
  }
  return (WebKitWebView*)F(g_object_new)(F(webkit_web_view_get_type)(), "web-context", context,
                                         "user-content-manager", content, NULL);
}

void oa_wv_set_callbacks(const oa_wv_callbacks* callbacks) { g_callbacks = *callbacks; }

void oa_wv_set_data_folder(const char* folder) {
  free(g_data_folder);
  g_data_folder = Copy(folder);
}

// A page in `folder`'s context (NULL: private), in an X11 holder or offscreen (holder = 0), loading `url`.
oa_page_id oa_wv_page_create(unsigned long holder, const char* url, bool hidden, const char* folder) {
  if (!Load() || (holder == 0) != g_wayland) {
    return 0;
  }
  WebKitWebContext* context = ContextFor(folder && *folder ? folder : NULL);
  WebKitUserContentManager* content = F(webkit_user_content_manager_new)();
  WebKitWebView* view = NewView(context, content, NULL);
  Page* page = NewPage(view, content, folder && *folder ? folder : NULL, !(folder && *folder));
  page->hidden = hidden;
  Reparent(page, holder);
  if (g_callbacks.page_created) {
    g_callbacks.page_created(g_callbacks.context, page->id);
  }
  if (url && *url) {
    F(webkit_web_view_load_uri)(view, url);
  }
  LOG("page %llu in holder %lx loads %s", (unsigned long long)page->id, holder, url ? url : "");
  return page->id;
}

// A link or script asking for a new window gets a page related to its opener, so the opener keeps `window.opener`;
// the shell gives it a tab and puts it in a holder (oa_wv_page_attach).
static GtkWidget* OnCreate(WebKitWebView* view, WebKitNavigationAction* action, gpointer data) {
  Page* opener = FindPage((oa_page_id)(uintptr_t)data);
  if (!opener) {
    return NULL;
  }
  // The view runs with its opener's user content manager (see InstallScripts), so the page keeps that one.
  WebKitUserContentManager* content = F(g_object_ref)(opener->content);
  WebKitWebView* created = NewView(NULL, content, view);
  Page* page = NewPage(created, content, opener->folder, opener->ephemeral);
  page->hidden = true;
  const guint modifiers = F(webkit_navigation_action_get_modifiers)(action);
  const bool background = (modifiers & GDK_CONTROL_MASK) && !(modifiers & GDK_SHIFT_MASK);
  const char* uri = F(webkit_uri_request_get_uri)(F(webkit_navigation_action_get_request)(action));
  if (g_callbacks.page_created) {
    g_callbacks.page_created(g_callbacks.context, page->id);
  }
  if (g_callbacks.page_opened) {
    g_callbacks.page_opened(g_callbacks.context, opener->id, page->id, uri ? uri : "", !background);
  }
  return (GtkWidget*)created;
}

bool oa_wv_page_attach(oa_page_id id, unsigned long holder) {
  Page* page = FindPage(id);
  if (!page || (holder == 0) != g_wayland) {
    return false;
  }
  page->hidden = false;
  Reparent(page, holder);
  return true;
}

void oa_wv_page_load(oa_page_id id, const char* url) {
  Page* page = FindPage(id);
  LOG("page %llu loads %s (%s)", (unsigned long long)id, url, page ? "found" : "missing");
  if (page) {
    F(webkit_web_view_load_uri)(page->view, url);
  }
}

void oa_wv_page_command(oa_page_id id, int command) {
  Page* page = FindPage(id);
  if (!page) {
    return;
  }
  switch (command) {
    case 0:
      F(webkit_web_view_go_back)(page->view);
      break;
    case 1:
      F(webkit_web_view_go_forward)(page->view);
      break;
    case 2:
      F(webkit_web_view_reload)(page->view);
      break;
    case 3:
      F(webkit_web_view_stop_loading)(page->view);
      break;
    case 4:
      F(webkit_web_view_reload_bypass_cache)(page->view);
      break;
    default:
      break;
  }
}

void oa_wv_page_set_pip(oa_page_id id, bool active);

void oa_wv_page_set_hidden(oa_page_id id, bool hidden) {
  Page* page = FindPage(id);
  if (!page) {
    return;
  }
  // The page showing in its tab again brings its video back from Picture in Picture.
  if (!hidden && page->pip) {
    oa_wv_page_set_pip(id, false);
  }
  if (page->pip) {
    return;
  }
  page->hidden = hidden;
  if (g_wayland) {
    page->buttons = 0;
    page->dirty = true;
    if (hidden) OffscreenFocus(page, false);
  }
  if (hidden) {
    F(gtk_widget_hide)(page->window);
  } else if (page->attached) {
    F(gtk_widget_show_all)(page->window);
  }
}

void oa_wv_page_set_focus(oa_page_id id, bool focus) {
  Page* page = FindPage(id);
  if (!page) return;
  if (g_wayland) {
    if (page->attached && !page->hidden && !page->pip) OffscreenFocus(page, focus);
    return;
  }
  if (!focus) {
    return;
  }
  GdkWindow* window = F(gtk_widget_get_window)(page->window);
  if (window && page->attached && !page->hidden) {
    Display* display = F(gdk_x11_display_get_xdisplay)(F(gdk_window_get_display)(window));
    XSetInputFocus(display, F(gdk_x11_window_get_xid)(window), RevertToParent, CurrentTime);
    // Sent now, not when GTK's loop next flushes: a pop-up of the shell's that takes the keyboard meanwhile (a
    // page's prompt right after its confirm) would lose it to this older request.
    XFlush(display);
  }
  F(gtk_widget_grab_focus)((GtkWidget*)page->view);
}

void oa_wv_page_set_bounds(oa_page_id id, int x, int y, int width, int height) {
  Page* page = FindPage(id);
  if (!page || width <= 0 || height <= 0) {
    return;
  }
  if (g_wayland) {
    const int scale = F(gtk_widget_get_scale_factor)(page->window);
    page->width = 1 + (width - 1) / scale;
    page->height = 1 + (height - 1) / scale;
    if (!page->pip) F(gtk_widget_set_size_request)((GtkWidget*)page->view, page->width, page->height);
    return;
  }
  // The X11 holder is measured in device pixels. GTK takes logical coordinates and applies
  // its own integer scale, which can differ from the shell's scale. Cover partial units at
  // the right and bottom edges. The holder clips any excess.
  const int scale = F(gtk_widget_get_scale_factor)(page->window);
  F(gtk_window_move)((GtkWindow*)page->window, x / scale, y / scale);
  F(gtk_window_resize)((GtkWindow*)page->window, 1 + (width - 1) / scale, 1 + (height - 1) / scale);
}

static void FreeList(char** list, size_t count);
static int PagesSharing(WebKitUserContentManager* manager);
static void InstallScripts(WebKitUserContentManager* manager);

void oa_wv_page_close(oa_page_id id) {
  Page* page = FindPage(id);
  if (!page) {
    return;
  }
  GtkWidget* pip = page->pip;
  if (pip) {
    page->pip = NULL;
    F(g_signal_handlers_disconnect_matched)(pip, G_SIGNAL_MATCH_DATA, 0, 0, NULL, NULL, (gpointer)(uintptr_t)id);
    if (g_wayland) F(gtk_widget_reparent)((GtkWidget*)page->view, page->window);
  }
  page->closed = true;
  ResetSecurity(page);
  WithdrawPrompts(id);
  CloseDialogs(id);
  ForgetMenu(id);
  F(g_signal_handlers_disconnect_matched)(page->view, G_SIGNAL_MATCH_DATA, 0, 0, NULL, NULL,
                                          (gpointer)(uintptr_t)page->id);
  F(g_signal_handlers_disconnect_matched)(page->content, G_SIGNAL_MATCH_DATA, 0, 0, NULL, NULL,
                                          (gpointer)(uintptr_t)page->id);
  // The parent belongs to a different X connection. Finish GTK's unmap and destroy
  // requests before page_closed lets the shell destroy the parent. When the server
  // already took the entire window tree, the child's XID is gone too.
  GdkWindow* window = !g_wayland && page->holder ? F(gtk_widget_get_window)(page->window) : NULL;
  GdkDisplay* display = window ? F(gdk_window_get_display)(window) : NULL;
  if (display) F(gdk_x11_display_error_trap_push)(display);
  F(gtk_widget_destroy)(page->window);
  // On X11 the PiP window is the page's parent. Destroying it first unmaps the
  // child behind GTK's back, turning GTK's later unmap into a BadWindow error.
  if (pip) F(gtk_widget_destroy)(pip);
  if (display) {
    int error = F(gdk_x11_display_error_trap_pop)(display);
    if (error && error != BadWindow) {
      fprintf(stderr, "openarc webview: X error %d closing page window\n", error);
    }
  }
  FreeList(page->scripts, page->script_count);
  FreeList(page->frame_scripts, page->frame_script_count);
  FreeList(page->filter_names, page->filter_count);
  free(page->script_main);
  free(page->script_url);
  page->scripts = page->frame_scripts = page->filter_names = NULL;
  page->script_main = NULL;
  page->script_url = NULL;
  page->script_count = page->frame_script_count = page->filter_count = 0;
  // The pages sharing its manager keep theirs, now without its.
  if (PagesSharing(page->content) > 0) {
    InstallScripts(page->content);
  }
  F(g_object_unref)(page->content);
  if (g_callbacks.page_closed) {
    g_callbacks.page_closed(g_callbacks.context, id);
  }
}

// MARK: Scripts and content rules

// A page opened by another (`window.open`, a link with a target) is a view related to its opener, which keeps
// `window.opener`; WebKitGTK gives such a view its opener's user content manager whatever manager it is made with,
// so the pages of one opener share one. Each page keeps its own scripts and lists here, and the shared manager
// holds them all: a page's main-frame scripts guarded to its address, and a mark of the page that its messages
// carry, so each message reaches the page that sent it.

static void FreeList(char** list, size_t count) {
  for (size_t index = 0; index < count; index++) {
    free(list[index]);
  }
  free(list);
}

static char** CopyList(const char* const* list, size_t count) {
  char** copy = calloc(count ? count : 1, sizeof *copy);
  for (size_t index = 0; index < count; index++) {
    copy[index] = Copy(list[index]);
  }
  return copy;
}

// How many open pages use `manager`.
static int PagesSharing(WebKitUserContentManager* manager) {
  int count = 0;
  for (Page* page = g_pages; page; page = page->next) {
    count += !page->closed && page->content == manager;
  }
  return count;
}

// `text` as a JavaScript string literal.
static char* JSString(const char* text) {
  size_t length = 2;
  for (const char* c = text; *c; c++) {
    length += (*c == '"' || *c == '\\' || (unsigned char)*c < 0x20) ? 6 : 1;
  }
  char* out = malloc(length + 1);
  char* end = out;
  *end++ = '"';
  for (const char* c = text; *c; c++) {
    if (*c == '"' || *c == '\\') {
      *end++ = '\\';
      *end++ = *c;
    } else if ((unsigned char)*c < 0x20) {
      end += sprintf(end, "\\u%04x", (unsigned char)*c);
    } else {
      *end++ = *c;
    }
  }
  *end++ = '"';
  *end = 0;
  return out;
}

static void AddScript(WebKitUserContentManager* manager, const char* source, bool main_only) {
  WebKitUserScript* script = F(webkit_user_script_new)(
      source, main_only ? WEBKIT_USER_CONTENT_INJECT_TOP_FRAME : WEBKIT_USER_CONTENT_INJECT_ALL_FRAMES,
      WEBKIT_USER_SCRIPT_INJECT_AT_DOCUMENT_START, NULL, NULL);
  F(webkit_user_content_manager_add_script)(manager, script);
  F(webkit_user_script_unref)(script);
}

// Whether `source` is among the first `count` of `sources`.
static bool Listed(const char* const* sources, size_t count, const char* source) {
  for (size_t index = 0; index < count; index++) {
    if (!strcmp(sources[index], source)) {
      return true;
    }
  }
  return false;
}

// Puts the scripts of every page using `manager` into it. A script for every frame runs in every page sharing the
// manager, so each such script goes in once: the media observer, which each page has, and a frame's Boost that two
// pages ask for would otherwise run twice in each document.
static void InstallScripts(WebKitUserContentManager* manager) {
  F(webkit_user_content_manager_remove_all_scripts)(manager);
  WebKitUserScript* share = F(webkit_user_script_new_for_world)(
      kShareClick, WEBKIT_USER_CONTENT_INJECT_TOP_FRAME, WEBKIT_USER_SCRIPT_INJECT_AT_DOCUMENT_START, kShareWorld,
      NULL, NULL);
  F(webkit_user_content_manager_add_script)(manager, share);
  F(webkit_user_script_unref)(share);
  const bool shared = PagesSharing(manager) > 1;
  const char** added = NULL;
  size_t added_count = 0;
  for (Page* page = g_pages; page; page = page->next) {
    if (page->closed || page->content != manager) {
      continue;
    }
    char* address = JSString(page->script_url ? page->script_url : "");
    if (shared) {
      char mark[8192];
      snprintf(mark, sizeof mark, "if (location.href === %s) window.__openArcPage = %llu;", address,
               (unsigned long long)page->id);
      AddScript(manager, mark, true);
    }
    for (size_t index = 0; index < page->script_count; index++) {
      if (shared && page->script_main[index]) {
        const size_t length = strlen(page->scripts[index]) + strlen(address) + 64;
        char* guarded = malloc(length);
        snprintf(guarded, length, "if (location.href === %s) {\n%s\n}", address, page->scripts[index]);
        AddScript(manager, guarded, true);
        free(guarded);
      } else if (page->script_main[index] || !Listed(added, added_count, page->scripts[index])) {
        AddScript(manager, page->scripts[index], page->script_main[index]);
        if (!page->script_main[index]) {
          added = realloc(added, (added_count + 1) * sizeof *added);
          added[added_count++] = page->scripts[index];
        }
      }
    }
    for (size_t index = 0; index < page->frame_script_count; index++) {
      if (!Listed(added, added_count, page->frame_scripts[index])) {
        AddScript(manager, page->frame_scripts[index], false);
        added = realloc(added, (added_count + 1) * sizeof *added);
        added[added_count++] = page->frame_scripts[index];
      }
    }
    free(address);
  }
  free(added);
}

// Replaces the page's scripts for the document at `url`: `sources` run at document start, `main_only` marks those
// for the main frame alone. The scripts added for its frames go with the old document.
void oa_wv_page_set_scripts(oa_page_id id, const char* url, const char* const* sources, const bool* main_only,
                            size_t count) {
  Page* page = FindPage(id);
  if (!page) {
    return;
  }
  FreeList(page->scripts, page->script_count);
  free(page->script_main);
  FreeList(page->frame_scripts, page->frame_script_count);
  free(page->script_url);
  page->scripts = CopyList(sources, count);
  page->script_main = calloc(count ? count : 1, sizeof *page->script_main);
  memcpy(page->script_main, main_only, count * sizeof *main_only);
  page->script_count = count;
  page->frame_scripts = NULL;
  page->frame_script_count = 0;
  page->script_url = Copy(url);
  InstallScripts(page->content);
}

// Adds scripts for every frame at document start, beside the page's (the next main-frame navigation replaces all).
void oa_wv_page_add_frame_scripts(oa_page_id id, const char* const* sources, size_t count) {
  Page* page = FindPage(id);
  if (!page || !count) {
    return;
  }
  page->frame_scripts = realloc(page->frame_scripts, (page->frame_script_count + count) * sizeof *page->frame_scripts);
  for (size_t index = 0; index < count; index++) {
    // A script the manager already holds (the frame loaded the address before, or a page sharing the manager has
    // a frame there) goes in once.
    bool held = false;
    for (Page* other = g_pages; other && !held; other = other->next) {
      held = !other->closed && other->content == page->content &&
             Listed((const char* const*)other->frame_scripts, other->frame_script_count, sources[index]);
    }
    page->frame_scripts[page->frame_script_count++] = Copy(sources[index]);
    if (!held) {
      AddScript(page->content, sources[index], false);
    }
  }
}

// Whether a message from a page's scripts through `manager` is `page`'s: a shared manager tells every page using it,
// and the message names the page its document belongs to.
static bool MessageIsFor(Page* page, JSCValue* value) {
  if (PagesSharing(page->content) < 2) {
    return true;
  }
  uint64_t sender = 0;
  if (value && F(jsc_value_is_object)(value)) {
    JSCValue* mark = F(jsc_value_object_get_property)(value, "page");
    if (mark && F(jsc_value_is_number)(mark)) {
      sender = (uint64_t)F(jsc_value_to_double)(mark);
    }
    if (mark) {
      F(g_object_unref)(mark);
    }
  }
  if (sender) {
    return sender == page->id;
  }
  // Unmarked: the oldest page using the manager takes it.
  for (Page* other = g_pages; other; other = other->next) {
    if (!other->closed && other->content == page->content && other->id < page->id) {
      return false;
    }
  }
  return true;
}

static WebKitUserContentFilterStore* FilterStore(void) {
  if (!g_filter_store) {
    char path[4096];
    snprintf(path, sizeof path, "%s/ContentFilters", g_data_folder ? g_data_folder : "/tmp/openarc-webkitgtk");
    g_filter_store = F(webkit_user_content_filter_store_new)(path);
  }
  return g_filter_store;
}

// The page uses the blocker's lists `names` (by the names oa_wv_set_content_rules installed); a manager several
// pages share uses each of their lists.
void oa_wv_page_set_filters(oa_page_id id, const char* const* names, size_t count) {
  Page* page = FindPage(id);
  if (!page) {
    return;
  }
  FreeList(page->filter_names, page->filter_count);
  page->filter_names = CopyList(names, count);
  page->filter_count = count;
  F(webkit_user_content_manager_remove_all_filters)(page->content);
  for (Filter* filter = g_filters; filter; filter = filter->next) {
    bool used = false;
    for (Page* other = g_pages; other && !used; other = other->next) {
      if (other->closed || other->content != page->content) {
        continue;
      }
      for (size_t index = 0; index < other->filter_count && !used; index++) {
        used = !strcmp(filter->name, other->filter_names[index]);
      }
    }
    if (used) {
      F(webkit_user_content_manager_add_filter)(page->content, filter->filter);
    }
  }
}

typedef struct {
  char* name;
  char* identifier;
  char* json;
} RulesWork;

static void InstallFilter(const char* name, WebKitUserContentFilter* found) {
  for (Filter* filter = g_filters; filter; filter = filter->next) {
    if (!strcmp(filter->name, name)) {
      F(webkit_user_content_filter_unref)(filter->filter);
      filter->filter = F(webkit_user_content_filter_ref)(found);
      return;
    }
  }
  Filter* filter = calloc(1, sizeof *filter);
  filter->name = Copy(name);
  filter->filter = F(webkit_user_content_filter_ref)(found);
  filter->next = g_filters;
  g_filters = filter;
}

typedef struct {
  char* prefix;
  char* keep;
} Cleanup;

static void OnIdentifiers(GObject* source, GAsyncResult* result, gpointer data) {
  Cleanup* cleanup = data;
  gchar** identifiers = F(webkit_user_content_filter_store_fetch_identifiers_finish)(
      (WebKitUserContentFilterStore*)source, result);
  for (gchar** identifier = identifiers; identifier && *identifier; identifier++) {
    if (!strncmp(*identifier, cleanup->prefix, strlen(cleanup->prefix)) && strcmp(*identifier, cleanup->keep)) {
      F(webkit_user_content_filter_store_remove)(FilterStore(), *identifier, NULL, NULL, NULL);
    }
  }
  if (identifiers) {
    F(g_strfreev)(identifiers);
  }
  free(cleanup->prefix);
  free(cleanup->keep);
  free(cleanup);
}

static void Installed(RulesWork* work, WebKitUserContentFilter* filter) {
  InstallFilter(work->name, filter);
  // Older compilations of the same list go.
  Cleanup* cleanup = calloc(1, sizeof *cleanup);
  char prefix[512];
  snprintf(prefix, sizeof prefix, "openarc-shell.%s.", work->name);
  cleanup->prefix = Copy(prefix);
  cleanup->keep = Copy(work->identifier);
  F(webkit_user_content_filter_store_fetch_identifiers)(FilterStore(), NULL, OnIdentifiers, cleanup);
}

static void FreeRulesWork(RulesWork* work) {
  free(work->name);
  free(work->identifier);
  free(work->json);
  free(work);
}

static void OnFilterSaved(GObject* source, GAsyncResult* result, gpointer data) {
  RulesWork* work = data;
  GError* error = NULL;
  WebKitUserContentFilter* filter =
      F(webkit_user_content_filter_store_save_finish)((WebKitUserContentFilterStore*)source, result, &error);
  if (filter) {
    Installed(work, filter);
    F(webkit_user_content_filter_unref)(filter);
  } else {
    fprintf(stderr, "openarc webview: content rules %s not compiled: %s\n", work->name,
            error ? error->message : "unknown");
  }
  if (error) {
    F(g_error_free)(error);
  }
  FreeRulesWork(work);
}

static void OnFilterLoaded(GObject* source, GAsyncResult* result, gpointer data) {
  RulesWork* work = data;
  GError* error = NULL;
  WebKitUserContentFilter* filter =
      F(webkit_user_content_filter_store_load_finish)((WebKitUserContentFilterStore*)source, result, &error);
  if (error) {
    F(g_error_free)(error);
  }
  if (filter) {
    Installed(work, filter);
    F(webkit_user_content_filter_unref)(filter);
    FreeRulesWork(work);
    return;
  }
  if (!work->json) {
    FreeRulesWork(work);
    return;
  }
  GBytes* bytes = F(g_bytes_new)(work->json, strlen(work->json));
  F(webkit_user_content_filter_store_save)(FilterStore(), work->identifier, bytes, NULL, OnFilterSaved, work);
  F(g_bytes_unref)(bytes);
}

void oa_wv_set_content_rules(const char* name, const char* identifier, const char* json) {
  if (!Load()) {
    return;
  }
  RulesWork* work = calloc(1, sizeof *work);
  work->name = Copy(name);
  work->identifier = Copy(identifier);
  work->json = json ? Copy(json) : NULL;
  F(webkit_user_content_filter_store_load)(FilterStore(), identifier, NULL, OnFilterLoaded, work);
}

typedef struct {
  void (*done)(void*, bool);
  void* context;
} HasWork;

static void OnHasLoaded(GObject* source, GAsyncResult* result, gpointer data) {
  HasWork* work = data;
  GError* error = NULL;
  WebKitUserContentFilter* filter =
      F(webkit_user_content_filter_store_load_finish)((WebKitUserContentFilterStore*)source, result, &error);
  if (error) {
    F(g_error_free)(error);
  }
  work->done(work->context, filter != NULL);
  if (filter) {
    F(webkit_user_content_filter_unref)(filter);
  }
  free(work);
}

void oa_wv_has_content_rules(const char* identifier, void (*done)(void*, bool), void* context) {
  if (!Load()) {
    done(context, false);
    return;
  }
  HasWork* work = calloc(1, sizeof *work);
  work->done = done;
  work->context = context;
  F(webkit_user_content_filter_store_load)(FilterStore(), identifier, NULL, OnHasLoaded, work);
}

static void OnSiteDataCleared(GObject* source, GAsyncResult* result, gpointer data) {
  HasWork* work = data;
  GError* error = NULL;
  gboolean ok = F(webkit_website_data_manager_clear_finish)((WebKitWebsiteDataManager*)source, result, &error);
  if (error) {
    F(g_error_free)(error);
  }
  work->done(work->context, ok);
  free(work);
}

void oa_wv_clear_site_data(const char* folder, void (*done)(void*, bool), void* context) {
  if (!folder || !*folder || !Load()) {
    done(context, false);
    return;
  }
  WebKitWebsiteDataManager* manager = F(webkit_web_context_get_website_data_manager)(ContextFor(folder));
  HasWork* work = calloc(1, sizeof *work);
  work->done = done;
  work->context = context;
  WebKitWebsiteDataTypes types = WEBKIT_WEBSITE_DATA_MEMORY_CACHE | WEBKIT_WEBSITE_DATA_DISK_CACHE |
      WEBKIT_WEBSITE_DATA_COOKIES | WEBKIT_WEBSITE_DATA_SESSION_STORAGE | WEBKIT_WEBSITE_DATA_LOCAL_STORAGE |
      WEBKIT_WEBSITE_DATA_INDEXEDDB_DATABASES | WEBKIT_WEBSITE_DATA_SERVICE_WORKER_REGISTRATIONS |
      WEBKIT_WEBSITE_DATA_DOM_CACHE;
  F(webkit_website_data_manager_clear)(manager, types, 0, NULL, OnSiteDataCleared, work);
}

// MARK: Find

static void ReportFind(Page* page) {
  if (g_callbacks.find_result) {
    g_callbacks.find_result(g_callbacks.context, page->id, page->find_count, page->find_count ? page->find_active : 0);
  }
}

static void OnCountedMatches(WebKitFindController* controller, guint count, gpointer data) {
  (void)controller;
  Page* page = FindPage((oa_page_id)(uintptr_t)data);
  if (!page) {
    return;
  }
  page->find_count = count == G_MAXUINT ? 1000 : (int64_t)count;
  if (page->find_active < 1 || page->find_active > page->find_count) {
    page->find_active = 1;
  }
  ReportFind(page);
}

static void OnFailedToFind(WebKitFindController* controller, gpointer data) {
  (void)controller;
  Page* page = FindPage((oa_page_id)(uintptr_t)data);
  if (page) {
    page->find_count = 0;
    page->find_active = 0;
    ReportFind(page);
  }
}

// WebKitGTK reports how many matches there are, not which one is selected: the layer counts the moves itself.
void oa_wv_page_find(oa_page_id id, const char* text, bool forward) {
  Page* page = FindPage(id);
  if (!page) {
    return;
  }
  WebKitFindController* controller = F(webkit_web_view_get_find_controller)(page->view);
  if (!page->find_text) {
    ConnectSignal(controller, "counted-matches", G_CALLBACK(OnCountedMatches), (gpointer)(uintptr_t)page->id);
    ConnectSignal(controller, "failed-to-find-text", G_CALLBACK(OnFailedToFind), (gpointer)(uintptr_t)page->id);
  }
  const guint options = WEBKIT_FIND_OPTIONS_CASE_INSENSITIVE | WEBKIT_FIND_OPTIONS_WRAP_AROUND;
  if (page->find_text && !strcmp(page->find_text, text) && page->find_count > 0) {
    if (forward) {
      F(webkit_find_controller_search_next)(controller);
      page->find_active = page->find_active % page->find_count + 1;
    } else {
      F(webkit_find_controller_search_previous)(controller);
      page->find_active = page->find_active <= 1 ? page->find_count : page->find_active - 1;
    }
    ReportFind(page);
    return;
  }
  free(page->find_text);
  page->find_text = Copy(text);
  page->find_active = 1;
  page->find_count = 0;
  if (!*text) {
    ReportFind(page);
    return;
  }
  F(webkit_find_controller_search)(controller, text, options | (forward ? 0 : WEBKIT_FIND_OPTIONS_BACKWARDS), 1000);
  F(webkit_find_controller_count_matches)(controller, text, options, 1000);
}

void oa_wv_page_stop_finding(oa_page_id id) {
  Page* page = FindPage(id);
  if (!page || !page->find_text) {
    return;
  }
  WebKitFindController* controller = F(webkit_web_view_get_find_controller)(page->view);
  // webkit_find_controller_search_finish ends the highlighting.
  F(webkit_find_controller_search_finish)(controller);
  free(page->find_text);
  page->find_text = Copy("");
  page->find_count = 0;
}

// MARK: Picture in Picture

// WebKitGTK has no Picture in Picture: the layer shows the page itself in a small window that stays above the
// others, its playing video alone filling it (a style the page's script gave it), and puts it back in its holder
// when the window closes or the tab shows again.
static const char kPipEnter[] =
    "(() => { const video = [...document.querySelectorAll('video')].find((v) => !v.paused) || "
    "document.querySelector('video'); if (!video) return false; video.setAttribute('data-openarc-pip', ''); "
    "const style = document.createElement('style'); style.id = '__openarc_pip'; style.textContent = "
    "'video[data-openarc-pip]{position:fixed!important;inset:0!important;width:100vw!important;"
    "height:100vh!important;max-width:none!important;max-height:none!important;margin:0!important;"
    "transform:none!important;z-index:2147483647!important;background:#000!important;object-fit:contain!important}"
    "html,body{overflow:hidden!important}'; document.documentElement.appendChild(style); return true; })()";
static const char kPipLeave[] =
    "(() => { const style = document.getElementById('__openarc_pip'); if (style) style.remove(); "
    "for (const video of document.querySelectorAll('video[data-openarc-pip]')) "
    "video.removeAttribute('data-openarc-pip'); })()";

static Display* DisplayOf(GtkWidget* widget) {
  if (g_wayland) return NULL;
  GdkWindow* window = F(gtk_widget_get_window)(widget);
  return window ? F(gdk_x11_display_get_xdisplay)(F(gdk_window_get_display)(window)) : NULL;
}

static void FitPip(Page* page) {
  gint width = 0, height = 0;
  F(gtk_window_get_size)((GtkWindow*)page->pip, &width, &height);
  F(gtk_window_resize)((GtkWindow*)page->window, width, height);
}

static gboolean OnPipConfigure(GtkWidget* widget, GdkEvent* event, gpointer data) {
  (void)widget;
  (void)event;
  Page* page = FindPage((oa_page_id)(uintptr_t)data);
  if (page && page->pip) {
    FitPip(page);
  }
  return FALSE;
}

static gboolean OnPipDelete(GtkWidget* widget, GdkEvent* event, gpointer data) {
  (void)widget;
  (void)event;
  oa_wv_page_set_pip((oa_page_id)(uintptr_t)data, false);
  return TRUE;
}

typedef struct {
  oa_page_id page;
} PipWork;

static void OnPipStyled(GObject* source, GAsyncResult* result, gpointer data) {
  PipWork* work = data;
  JSCValue* value = F(webkit_web_view_evaluate_javascript_finish)((WebKitWebView*)source, result, NULL);
  char* json = value ? F(jsc_value_to_json)(value, 0) : NULL;
  const bool has_video = json && !strcmp(json, "true");
  if (json) {
    F(g_free)(json);
  }
  if (value) {
    F(g_object_unref)(value);
  }
  Page* page = FindPage(work->page);
  free(work);
  if (!page || page->pip || !has_video) {
    return;
  }
  GtkWidget* pip = F(gtk_window_new)(GTK_WINDOW_TOPLEVEL);
  F(gtk_window_set_title)((GtkWindow*)pip, "Picture in Picture");
  F(gtk_window_set_keep_above)((GtkWindow*)pip, TRUE);
  F(gtk_window_set_default_size)((GtkWindow*)pip, 480, 270);
  GdkScreen* screen = F(gdk_screen_get_default)();
  if (screen) {
    F(gtk_window_move)((GtkWindow*)pip, F(gdk_screen_get_width)(screen) - 480 - 24,
                       F(gdk_screen_get_height)(screen) - 270 - 64);
  }
  F(gtk_widget_realize)(pip);
  page->pip = pip;
  gpointer data_id = (gpointer)(uintptr_t)page->id;
  if (g_wayland) {
    F(gtk_widget_set_size_request)((GtkWidget*)page->view, -1, -1);
    F(gtk_widget_reparent)((GtkWidget*)page->view, pip);
  } else {
    ConnectSignal(pip, "configure-event", G_CALLBACK(OnPipConfigure), data_id);
  }
  ConnectSignal(pip, "delete-event", G_CALLBACK(OnPipDelete), data_id);
  Display* display = DisplayOf(page->window);
  if (display) {
    XReparentWindow(display, F(gdk_x11_window_get_xid)(F(gtk_widget_get_window)(page->window)),
                    F(gdk_x11_window_get_xid)(F(gtk_widget_get_window)(pip)), 0, 0);
    XSync(display, False);
  }
  F(gtk_widget_show_all)(pip);
  if (!g_wayland) {
    F(gtk_widget_show_all)(page->window);
    F(gtk_window_resize)((GtkWindow*)page->window, 480, 270);
  }
  if (g_callbacks.picture_in_picture_changed) {
    g_callbacks.picture_in_picture_changed(g_callbacks.context, page->id, true);
  }
}

void oa_wv_page_set_pip(oa_page_id id, bool active) {
  Page* page = FindPage(id);
  if (!page || active == (page->pip != NULL)) {
    return;
  }
  if (active) {
    PipWork* work = malloc(sizeof *work);
    work->page = id;
    F(webkit_web_view_evaluate_javascript)(page->view, kPipEnter, -1, NULL, NULL, NULL, OnPipStyled, work);
    return;
  }
  GtkWidget* pip = page->pip;
  page->pip = NULL;
  F(g_signal_handlers_disconnect_matched)(pip, G_SIGNAL_MATCH_DATA, 0, 0, NULL, NULL, (gpointer)(uintptr_t)id);
  F(webkit_web_view_evaluate_javascript)(page->view, kPipLeave, -1, NULL, NULL, NULL, NULL, NULL);
  Display* display = DisplayOf(page->window);
  if (g_wayland) {
    F(gtk_widget_reparent)((GtkWidget*)page->view, page->window);
    F(gtk_widget_set_size_request)((GtkWidget*)page->view, page->width, page->height);
    page->dirty = true;
  } else if (display && page->holder) {
    XReparentWindow(display, F(gdk_x11_window_get_xid)(F(gtk_widget_get_window)(page->window)), (Window)page->holder,
                    0, 0);
    XSync(display, False);
  }
  if (page->hidden) {
    F(gtk_widget_hide)(page->window);
  }
  F(gtk_widget_destroy)(pip);
  if (g_callbacks.picture_in_picture_changed) {
    g_callbacks.picture_in_picture_changed(g_callbacks.context, page->id, false);
  }
}

// MARK: Zoom, media, print, tools

// GTK offscreen windows normally have scale 1 even on HiDPI. Keep user zoom independent of output changes.
void oa_wv_page_set_device_scale(oa_page_id id, float scale) {
  Page* page = FindPage(id);
  if (!g_wayland || !page || !(scale > 0)) return;
  double factor = scale / F(gtk_widget_get_scale_factor)(page->window);
  if (factor == page->device_scale) return;
  double zoom = F(webkit_web_view_get_zoom_level)(page->view) / page->device_scale;
  page->device_scale = factor;
  F(webkit_web_view_set_zoom_level)(page->view, zoom * factor);
}


double oa_wv_page_zoom(oa_page_id id) {
  Page* page = FindPage(id);
  return page ? F(webkit_web_view_get_zoom_level)(page->view) / page->device_scale : 1;
}

void oa_wv_page_set_zoom(oa_page_id id, double zoom) {
  Page* page = FindPage(id);
  if (page) {
    F(webkit_web_view_set_zoom_level)(page->view, zoom * page->device_scale);
  }
}

void oa_wv_page_set_muted(oa_page_id id, bool muted) {
  Page* page = FindPage(id);
  if (page && p_webkit_web_view_set_is_muted) {
    F(webkit_web_view_set_is_muted)(page->view, muted);
  }
}

// The print dialog of a page's print operation. WebKit's own (webkit_print_operation_run_dialog, also what
// `window.print()` runs) is modal and runs a loop of its own, which would hold the shell's loop until it closes;
// this one shows without waiting, and its answer prints with the settings chosen.
static void OnPrintResponse(GtkDialog* dialog, gint response, gpointer data) {
  WebKitPrintOperation* operation = data;
  if (response == GTK_RESPONSE_OK) {
    GtkPrintSettings* settings = F(gtk_print_unix_dialog_get_settings)((GtkPrintUnixDialog*)dialog);
    F(webkit_print_operation_set_print_settings)(operation, settings);
    F(webkit_print_operation_set_page_setup)(operation,
                                             F(gtk_print_unix_dialog_get_page_setup)((GtkPrintUnixDialog*)dialog));
    F(webkit_print_operation_print)(operation);
    F(g_object_unref)(settings);
  }
  F(g_object_unref)(operation);
  F(gtk_widget_destroy)((GtkWidget*)dialog);
}

// Where no window manager focuses it (a bare X server), the dialog takes the keyboard as it shows.
static gboolean OnPrintDialogMapped(GtkWidget* dialog, GdkEvent* event, gpointer data) {
  (void)event;
  (void)data;
  GdkWindow* window = F(gtk_widget_get_window)(dialog);
  if (window && !g_wayland) {
    Display* display = F(gdk_x11_display_get_xdisplay)(F(gdk_window_get_display)(window));
    XSetInputFocus(display, F(gdk_x11_window_get_xid)(window), RevertToParent, CurrentTime);
    XFlush(display);
  }
  return FALSE;
}

// Takes a reference to `operation` until the dialog answers.
static void ShowPrintDialog(WebKitPrintOperation* operation) {
  GtkWidget* dialog = F(gtk_print_unix_dialog_new)(NULL, NULL);
  F(gtk_window_set_keep_above)((GtkWindow*)dialog, TRUE);
  ConnectSignal(dialog, "map-event", G_CALLBACK(OnPrintDialogMapped), NULL);
  ConnectSignal(dialog, "response", G_CALLBACK(OnPrintResponse), F(g_object_ref)(operation));
  F(gtk_window_present)((GtkWindow*)dialog);
}

// `window.print()`: the same dialog, in place of WebKit's modal one.
static gboolean OnPrintRequested(WebKitWebView* view, WebKitPrintOperation* operation, gpointer data) {
  (void)view;
  (void)data;
  ShowPrintDialog(operation);
  return TRUE;
}

void oa_wv_page_print(oa_page_id id) {
  Page* page = FindPage(id);
  if (!page) {
    return;
  }
  WebKitPrintOperation* operation = F(webkit_print_operation_new)(page->view);
  ShowPrintDialog(operation);
  F(g_object_unref)(operation);
}

// Web Inspector closed: where the keyboard went nowhere with its window (no window manager gives it on to a window
// inside another app's), it goes back to the page.
static gboolean OnInspectorClosed(WebKitWebInspector* inspector, gpointer data) {
  (void)inspector;
  Page* page = FindPage((oa_page_id)(uintptr_t)data);
  GdkWindow* window = page ? F(gtk_widget_get_window)(page->window) : NULL;
  if (window && !g_wayland) {
    Display* display = F(gdk_x11_display_get_xdisplay)(F(gdk_window_get_display)(window));
    Window focus = 0;
    int revert = 0;
    XGetInputFocus(display, &focus, &revert);
    if (focus == None || focus == PointerRoot || focus == DefaultRootWindow(display)) {
      oa_wv_page_set_focus(page->id, true);
    }
  }
  return FALSE;
}

static gboolean DetachInspector(gpointer data) {
  Page* page = FindPage((oa_page_id)(uintptr_t)data);
  if (page) {
    WebKitWebInspector* inspector = F(webkit_web_view_get_inspector)(page->view);
    if (F(webkit_web_inspector_get_web_view)(inspector)) {
      F(webkit_web_inspector_detach)(inspector);
    }
  }
  return G_SOURCE_REMOVE;
}

// WebKit opens the Web Inspector attached to the page when it opens before the call to detach it takes (its page
// loads in a process of its own): once attached, it detaches into its window.
static gboolean OnInspectorAttach(WebKitWebInspector* inspector, gpointer data) {
  (void)inspector;
  F(g_timeout_add)(0, DetachInspector, data);
  return FALSE;
}

// Web Inspector in a window of its own, which the shell docks beside the page as it docks Chromium's tools.
void oa_wv_page_show_devtools(oa_page_id id) {
  Page* page = FindPage(id);
  if (page) {
    WebKitWebInspector* inspector = F(webkit_web_view_get_inspector)(page->view);
    if (!page->watches_inspector) {
      page->watches_inspector = true;
      ConnectSignal(inspector, "closed", G_CALLBACK(OnInspectorClosed), (gpointer)(uintptr_t)page->id);
      ConnectSignal(inspector, "attach", G_CALLBACK(OnInspectorAttach), (gpointer)(uintptr_t)page->id);
    }
    // The command toggles the tools, as Chrome's does.
    if (F(webkit_web_inspector_get_web_view)(inspector)) {
      F(webkit_web_inspector_close)(inspector);
      return;
    }
    F(webkit_web_inspector_show)(inspector);
    F(webkit_web_inspector_detach)(inspector);
  }
}

bool oa_wv_page_editing_command(oa_page_id id, const char* command) {
  Page* page = FindPage(id);
  if (!page) {
    return false;
  }
  if (!strcmp(command, "Copy") || !strcmp(command, "Cut")) BeginCopy();
  F(webkit_web_view_execute_editing_command)(page->view, command);
  return true;
}

// MARK: Scripts

typedef struct {
  oa_done done;
  void* context;
} ScriptWork;

static void OnScriptDone(GObject* source, GAsyncResult* result, gpointer data, bool function) {
  ScriptWork* work = data;
  GError* error = NULL;
  JSCValue* value = function ? F(webkit_web_view_call_async_javascript_function_finish)((WebKitWebView*)source,
                                                                                         result, &error)
                             : F(webkit_web_view_evaluate_javascript_finish)((WebKitWebView*)source, result, &error);
  if (!value) {
    // An exception: its message, marked as one.
    char message[2048];
    snprintf(message, sizeof message, "\x01%s", error ? error->message : "");
    work->done(work->context, message);
  } else if (F(jsc_value_is_undefined)(value)) {
    work->done(work->context, "null");
  } else {
    char* json = F(jsc_value_to_json)(value, 0);
    work->done(work->context, json ? json : "null");
    if (json) {
      F(g_free)(json);
    }
  }
  if (value) {
    F(g_object_unref)(value);
  }
  if (error) {
    F(g_error_free)(error);
  }
  free(work);
}

static void OnEvaluated(GObject* source, GAsyncResult* result, gpointer data) {
  OnScriptDone(source, result, data, false);
}

static void OnCalled(GObject* source, GAsyncResult* result, gpointer data) { OnScriptDone(source, result, data, true); }

// Runs `script` in the main frame; `done` gets the value as JSON, NULL without a page, or "\x01" and the message of an
// exception.
void oa_wv_page_evaluate(oa_page_id id, const char* script, oa_done done, void* context) {
  Page* page = FindPage(id);
  if (!page) {
    done(context, NULL);
    return;
  }
  ScriptWork* work = malloc(sizeof *work);
  work->done = done;
  work->context = context;
  F(webkit_web_view_evaluate_javascript)(page->view, script, -1, NULL, NULL, NULL, OnEvaluated, work);
}

// Runs `expression` as `await (0, eval)(expression)`, as DevTools' Runtime.evaluate with awaitPromise.
void oa_wv_page_evaluate_awaited(oa_page_id id, const char* expression, oa_done done, void* context) {
  Page* page = FindPage(id);
  if (!page) {
    done(context, NULL);
    return;
  }
  ScriptWork* work = malloc(sizeof *work);
  work->done = done;
  work->context = context;
  GVariantBuilder builder;
  F(g_variant_builder_init)(&builder, (const GVariantType*)"a{sv}");
  F(g_variant_builder_add)(&builder, "{sv}", "__openArcExpression", F(g_variant_new_string)(expression));
  GVariant* arguments = F(g_variant_builder_end)(&builder);
  F(webkit_web_view_call_async_javascript_function)(page->view, "return await (0, eval)(__openArcExpression);", -1,
                                                    arguments, NULL, NULL, NULL, OnCalled, work);
}

// MARK: Pictures

typedef struct {
  oa_done_bytes done;
  void* context;
  double pixel_width;
  double fraction[4];
  bool region;
} SnapshotWork;

typedef struct {
  uint8_t* data;
  size_t length;
  size_t capacity;
} Buffer;

static cairo_status_t WritePng(void* closure, const unsigned char* data, unsigned int length) {
  Buffer* buffer = closure;
  if (buffer->length + length > buffer->capacity) {
    buffer->capacity = (buffer->length + length) * 2;
    buffer->data = realloc(buffer->data, buffer->capacity);
  }
  memcpy(buffer->data + buffer->length, data, length);
  buffer->length += length;
  return CAIRO_STATUS_SUCCESS;
}

static void OnSnapshot(GObject* source, GAsyncResult* result, gpointer data) {
  SnapshotWork* work = data;
  cairo_surface_t* surface = F(webkit_web_view_get_snapshot_finish)((WebKitWebView*)source, result, NULL);
  if (!surface) {
    work->done(work->context, NULL, 0);
    free(work);
    return;
  }
  const int width = F(cairo_image_surface_get_width)(surface);
  const int height = F(cairo_image_surface_get_height)(surface);
  double x = 0, y = 0, out_width = width, out_height = height, scale = 1;
  if (work->region) {
    x = work->fraction[0] * width;
    y = work->fraction[1] * height;
    out_width = work->fraction[2] * width;
    out_height = work->fraction[3] * height;
  } else if (work->pixel_width > 0 && width > work->pixel_width) {
    scale = work->pixel_width / width;
    out_width = work->pixel_width;
    out_height = height * scale;
  }
  if (out_width < 1 || out_height < 1) {
    F(cairo_surface_destroy)(surface);
    work->done(work->context, NULL, 0);
    free(work);
    return;
  }
  cairo_surface_t* output = F(cairo_image_surface_create)(CAIRO_FORMAT_ARGB32, (int)out_width, (int)out_height);
  cairo_t* cairo = F(cairo_create)(output);
  F(cairo_scale)(cairo, scale, scale);
  F(cairo_translate)(cairo, -x, -y);
  F(cairo_set_source_surface)(cairo, surface, 0, 0);
  F(cairo_paint)(cairo);
  F(cairo_destroy)(cairo);
  Buffer buffer = {0};
  F(cairo_surface_write_to_png_stream)(output, WritePng, &buffer);
  F(cairo_surface_destroy)(output);
  F(cairo_surface_destroy)(surface);
  work->done(work->context, buffer.data, buffer.length);
  free(buffer.data);
  free(work);
}

void oa_wv_page_snapshot(oa_page_id id, double pixel_width, const double* fraction, oa_done_bytes done,
                         void* context) {
  Page* page = FindPage(id);
  if (!page) {
    done(context, NULL, 0);
    return;
  }
  SnapshotWork* work = calloc(1, sizeof *work);
  work->done = done;
  work->context = context;
  work->pixel_width = pixel_width;
  if (fraction) {
    memcpy(work->fraction, fraction, sizeof work->fraction);
    work->region = true;
  }
  F(webkit_web_view_get_snapshot)(page->view, WEBKIT_SNAPSHOT_REGION_VISIBLE, WEBKIT_SNAPSHOT_OPTIONS_NONE, NULL,
                                  OnSnapshot, work);
}

// MARK: History, certificates, saving

// The back and forward list: `add` gets each entry's address and title, oldest first; returns the current index.
int oa_wv_page_history(oa_page_id id, void (*add)(void* list, const char* url, const char* title), void* list) {
  Page* page = FindPage(id);
  if (!page) {
    return -1;
  }
  WebKitBackForwardList* history = F(webkit_web_view_get_back_forward_list)(page->view);
  GList* back = F(webkit_back_forward_list_get_back_list)(history);
  int count = 0;
  // The back list runs from the nearest entry back.
  int back_count = 0;
  for (GList* item = back; item; item = item->next) {
    back_count++;
  }
  for (int index = back_count - 1; index >= 0; index--) {
    GList* item = back;
    for (int step = 0; step < index; step++) {
      item = item->next;
    }
    WebKitBackForwardListItem* entry = item->data;
    add(list, F(webkit_back_forward_list_item_get_uri)(entry), F(webkit_back_forward_list_item_get_title)(entry));
    count++;
  }
  F(g_list_free)(back);
  WebKitBackForwardListItem* current = F(webkit_back_forward_list_get_current_item)(history);
  const int current_index = count;
  if (current) {
    add(list, F(webkit_back_forward_list_item_get_uri)(current), F(webkit_back_forward_list_item_get_title)(current));
  } else {
    const char* uri = F(webkit_web_view_get_uri)(page->view);
    const char* title = F(webkit_web_view_get_title)(page->view);
    add(list, uri ? uri : "", title ? title : "");
  }
  GList* forward = F(webkit_back_forward_list_get_forward_list)(history);
  for (GList* item = forward; item; item = item->next) {
    WebKitBackForwardListItem* entry = item->data;
    add(list, F(webkit_back_forward_list_item_get_uri)(entry), F(webkit_back_forward_list_item_get_title)(entry));
  }
  F(g_list_free)(forward);
  return current_index;
}

bool oa_wv_page_go_to_history(oa_page_id id, int offset) {
  Page* page = FindPage(id);
  if (!page) {
    return false;
  }
  WebKitBackForwardListItem* item =
      F(webkit_back_forward_list_get_nth_item)(F(webkit_web_view_get_back_forward_list)(page->view), offset);
  if (!item) {
    return false;
  }
  F(webkit_web_view_go_to_back_forward_list_item)(page->view, item);
  return true;
}

void oa_wv_page_certificates(oa_page_id id, oa_done_bytes add, void* list) {
  Page* page = FindPage(id);
  GTlsCertificate* certificate = NULL;
  GTlsCertificateFlags flags = 0;
  if (!page || !page->committed || !page->finished ||
      !F(webkit_web_view_get_tls_info)(page->view, &certificate, &flags)) {
    return;
  }
  for (GTlsCertificate* item = certificate; item; item = F(g_tls_certificate_get_issuer)(item)) {
    GByteArray* der = NULL;
    F(g_object_get)(item, "certificate", &der, NULL);
    if (der) {
      add(list, der->data, der->len);
      // A GByteArray from a property is the caller's.
      F(g_byte_array_unref)(der);
    }
  }
}

static void OnSaved(GObject* source, GAsyncResult* result, gpointer data) {
  (void)source;
  (void)result;
  (void)data;
}

typedef struct {
  char* path;
} SaveWork;

static void OnResourceData(GObject* source, GAsyncResult* result, gpointer data) {
  SaveWork* work = data;
  gsize length = 0;
  guchar* bytes = F(webkit_web_resource_get_data_finish)((WebKitWebResource*)source, result, &length, NULL);
  if (bytes) {
    FILE* file = fopen(work->path, "wb");
    if (file) {
      fwrite(bytes, 1, length, file);
      fclose(file);
    }
    F(g_free)(bytes);
  }
  free(work->path);
  free(work);
}

// Saves the page: format 2 its HTML alone, else as one MHTML file, WebKitGTK's only complete form.
bool oa_wv_page_save(oa_page_id id, const char* path, int format) {
  Page* page = FindPage(id);
  if (!page) {
    return false;
  }
  if (format == 2) {
    WebKitWebResource* resource = F(webkit_web_view_get_main_resource)(page->view);
    if (!resource) {
      return false;
    }
    SaveWork* work = malloc(sizeof *work);
    work->path = Copy(path);
    F(webkit_web_resource_get_data)(resource, NULL, OnResourceData, work);
    return true;
  }
  GFile* file = F(g_file_new_for_path)(path);
  F(webkit_web_view_save_to_file)(page->view, file, WEBKIT_SAVE_MODE_MHTML, NULL, OnSaved, NULL);
  F(g_object_unref)(file);
  return true;
}

// MARK: View Source

typedef struct {
  oa_page_id page;
  char* address;
} SourceWork;

static void OnSourceRead(GObject* source, GAsyncResult* result, gpointer data) {
  SourceWork* work = data;
  GError* error = NULL;
  GBytes* bytes = F(soup_session_send_and_read_finish)((SoupSession*)source, result, &error);
  Page* page = FindPage(work->page);
  if (page && g_callbacks.source_page) {
    gsize length = 0;
    const char* text = bytes ? F(g_bytes_get_data)(bytes, &length) : (error ? error->message : "");
    char* body = strndup(text ? text : "", bytes ? length : strlen(text ? text : ""));
    char* html = NULL;
    g_callbacks.source_page(g_callbacks.context, work->address, body, AddToString, &html);
    if (html) {
      page->showing_source = true;
      F(webkit_web_view_load_alternate_html)(page->view, html, work->address, NULL);
    }
    free(html);
    free(body);
  }
  if (bytes) {
    F(g_bytes_unref)(bytes);
  }
  if (error) {
    F(g_error_free)(error);
  }
  F(g_object_unref)(source);
  free(work->address);
  free(work);
}

// WebKitGTK has no source page of its own: the layer reads the page's source text and shows it at the address.
static void ShowSource(Page* page, const char* address) {
  const char* inner = address + strlen("view-source:");
  // An address typed without its scheme (`view-source:example.com/`) is the web's, as Chromium reads it.
  char with_scheme[4096];
  if (!strstr(inner, "://")) {
    snprintf(with_scheme, sizeof with_scheme, "http://%s", inner);
    inner = with_scheme;
  }
  if (strncasecmp(inner, "http:", 5) && strncasecmp(inner, "https:", 6)) {
    return;
  }
  SoupSession* session = F(soup_session_new)();
  SoupMessage* message = F(soup_message_new)("GET", inner);
  if (!message) {
    F(g_object_unref)(session);
    return;
  }
  SourceWork* work = malloc(sizeof *work);
  work->page = page->id;
  work->address = Copy(address);
  F(soup_session_send_and_read_async)(session, message, G_PRIORITY_DEFAULT, NULL, OnSourceRead, work);
  F(g_object_unref)(message);
}

// MARK: Downloads

static void ReportDownload(Download* entry, int state) {
  if (!g_callbacks.download_updated) {
    return;
  }
  const int64_t received = (int64_t)F(webkit_download_get_received_data_length)(entry->download);
  const char* path = entry->path ? entry->path : "";
  const char* name = strrchr(path, '/');
  g_callbacks.download_updated(g_callbacks.context, entry->page, entry->id, name ? name + 1 : path,
                               entry->url ? entry->url : "", path, received, entry->total, entry->speed, state,
                               entry->profile);
}

static Download* FindDownload(WebKitDownload* download) {
  for (Download* entry = g_downloads; entry; entry = entry->next) {
    if (entry->download == download) {
      return entry;
    }
  }
  return NULL;
}

static void ForgetDownload(Download* done) {
  for (Download** link = &g_downloads; *link; link = &(*link)->next) {
    if (*link == done) {
      *link = done->next;
      F(g_object_unref)(done->download);
      free(done->folder);
      free(done->profile);
      free(done->path);
      free(done->url);
      free(done);
      return;
    }
  }
}

static gboolean OnDownloadDecideDestination(WebKitDownload* download, gchar* suggested, gpointer unused) {
  (void)unused;
  Download* entry = FindDownload(download);
  if (!entry || !entry->folder || !g_callbacks.download_path) {
    F(webkit_download_cancel)(download);
    return TRUE;
  }
  char* path = NULL;
  g_callbacks.download_path(g_callbacks.context, entry->folder, suggested ? suggested : "download", AddToString, &path);
  char* uri = path ? F(g_filename_to_uri)(path, NULL, NULL) : NULL;
  if (!uri) {
    free(path);
    F(webkit_download_cancel)(download);
    return TRUE;
  }
  free(entry->path);
  entry->path = path;
  F(webkit_download_set_allow_overwrite)(download, TRUE);
  F(webkit_download_set_destination)(download, uri);
  F(g_free)(uri);
  WebKitURIResponse* response = F(webkit_download_get_response)(download);
  entry->total = response ? (int64_t)F(webkit_uri_response_get_content_length)(response) : 0;
  ReportDownload(entry, 0);
  return TRUE;
}

static void OnDownloadData(WebKitDownload* download, guint64 length, gpointer unused) {
  (void)length;
  (void)unused;
  Download* entry = FindDownload(download);
  if (!entry || !entry->path) {
    return;
  }
  const gint64 now = F(g_get_monotonic_time)();
  if (now - entry->last_time < 500000) {
    return;
  }
  const int64_t received = (int64_t)F(webkit_download_get_received_data_length)(download);
  if (entry->last_time) {
    entry->speed = (received - entry->last_bytes) * 1000000 / (now - entry->last_time);
  }
  entry->last_time = now;
  entry->last_bytes = received;
  ReportDownload(entry, 0);
}

static void OnDownloadFinished(WebKitDownload* download, gpointer unused) {
  (void)unused;
  Download* entry = FindDownload(download);
  if (entry) {
    entry->total = (int64_t)F(webkit_download_get_received_data_length)(download);
    ReportDownload(entry, 1);
    ForgetDownload(entry);
  }
}

static void OnDownloadFailed(WebKitDownload* download, GError* error, gpointer unused) {
  (void)unused;
  Download* entry = FindDownload(download);
  if (entry) {
    // WEBKIT_DOWNLOAD_ERROR_CANCELLED_BY_USER is 400.
    ReportDownload(entry, error && error->code == 400 ? 2 : 3);
    // `finished` follows a failure; it finds nothing left.
    ForgetDownload(entry);
  }
}

static void OnDownloadStarted(WebKitWebContext* context, WebKitDownload* download, gpointer unused) {
  (void)context;
  (void)unused;
  Download* entry = calloc(1, sizeof *entry);
  entry->id = kDownloadTag | g_next_download++;
  entry->download = F(g_object_ref)(download);
  WebKitWebView* view = F(webkit_download_get_web_view)(download);
  Page* page = view ? PageOfView(view) : NULL;
  entry->page = page ? page->id : 0;
  // The source page can close before WebKit offers a file name.
  if (page && g_callbacks.download_folder) {
    g_callbacks.download_folder(g_callbacks.context, page->id, AddToString, &entry->folder, &entry->profile);
  }
  WebKitURIRequest* request = F(webkit_download_get_request)(download);
  entry->url = Copy(request ? F(webkit_uri_request_get_uri)(request) : "");
  entry->next = g_downloads;
  g_downloads = entry;
  ConnectSignal(download, "decide-destination", G_CALLBACK(OnDownloadDecideDestination), NULL);
  ConnectSignal(download, "received-data", G_CALLBACK(OnDownloadData), NULL);
  ConnectSignal(download, "finished", G_CALLBACK(OnDownloadFinished), NULL);
  ConnectSignal(download, "failed", G_CALLBACK(OnDownloadFailed), NULL);
}

void oa_wv_download_cancel(uint32_t id) {
  for (Download* entry = g_downloads; entry; entry = entry->next) {
    if (entry->id == id) {
      F(webkit_download_cancel)(entry->download);
      return;
    }
  }
}

// MARK: Cookies

typedef struct {
  void (*done)(void*);
  void* context;
  int pending;
} CookieBatch;

static void OnCookieAdded(GObject* source, GAsyncResult* result, gpointer data) {
  CookieBatch* batch = data;
  F(webkit_cookie_manager_add_cookie_finish)((WebKitCookieManager*)source, result, NULL);
  if (--batch->pending == 0) {
    batch->done(batch->context);
    free(batch);
  }
}

// A batch of cookies for the store of `folder` (NULL: private pages); each oa_wv_cookie_add adds one, and `done`
// runs once all are in after oa_wv_cookies_end.
void* oa_wv_cookies_begin(void (*done)(void*), void* context) {
  CookieBatch* batch = calloc(1, sizeof *batch);
  batch->done = done;
  batch->context = context;
  batch->pending = 1;
  return batch;
}

void oa_wv_cookie_add(void* batch_pointer, const char* folder, const char* name, const char* value,
                      const char* domain, const char* path, double expires, bool secure, bool http_only,
                      int same_site) {
  CookieBatch* batch = batch_pointer;
  if (!Load()) {
    return;
  }
  WebKitWebContext* context = ContextFor(folder && *folder ? folder : NULL);
  SoupCookie* cookie = F(soup_cookie_new)(name, value, domain, path && *path ? path : "/", -1);
  if (!cookie) {
    return;
  }
  if (expires > 0) {
    GDateTime* time = F(g_date_time_new_from_unix_utc)((gint64)expires);
    F(soup_cookie_set_expires)(cookie, time);
    F(g_date_time_unref)(time);
  }
  F(soup_cookie_set_secure)(cookie, secure);
  F(soup_cookie_set_http_only)(cookie, http_only);
  if (p_soup_cookie_set_same_site_policy) {
    F(soup_cookie_set_same_site_policy)(cookie, same_site == 2   ? SOUP_SAME_SITE_POLICY_STRICT
                                                : same_site == 1 ? SOUP_SAME_SITE_POLICY_LAX
                                                                 : SOUP_SAME_SITE_POLICY_NONE);
  }
  batch->pending++;
  F(webkit_cookie_manager_add_cookie)(CookiesOf(context), cookie, NULL, OnCookieAdded, batch);
  F(soup_cookie_free)(cookie);
}

void oa_wv_cookies_end(void* batch_pointer) {
  CookieBatch* batch = batch_pointer;
  if (--batch->pending == 0) {
    batch->done(batch->context);
    free(batch);
  }
}

typedef void (*oa_cookie_found)(void* context, const char* name, const char* value, const char* domain,
                                const char* path, double expires, bool secure, bool http_only, int same_site);

typedef struct {
  oa_cookie_found found;
  void (*done)(void*);
  void* context;
} CookieQuery;

static void OnCookies(GObject* source, GAsyncResult* result, gpointer data, bool all) {
  CookieQuery* query = data;
  GList* cookies = all ? F(webkit_cookie_manager_get_all_cookies_finish)((WebKitCookieManager*)source, result, NULL)
                       : F(webkit_cookie_manager_get_cookies_finish)((WebKitCookieManager*)source, result, NULL);
  for (GList* item = cookies; item; item = item->next) {
    SoupCookie* cookie = item->data;
    GDateTime* expires = F(soup_cookie_get_expires)(cookie);
    const int policy = p_soup_cookie_get_same_site_policy ? (int)F(soup_cookie_get_same_site_policy)(cookie) : 0;
    query->found(query->context, F(soup_cookie_get_name)(cookie), F(soup_cookie_get_value)(cookie),
                 F(soup_cookie_get_domain)(cookie), F(soup_cookie_get_path)(cookie),
                 expires ? (double)F(g_date_time_to_unix)(expires) : -1, F(soup_cookie_get_secure)(cookie),
                 F(soup_cookie_get_http_only)(cookie),
                 policy == SOUP_SAME_SITE_POLICY_STRICT ? 2 : policy == SOUP_SAME_SITE_POLICY_LAX ? 1 : 0);
    F(soup_cookie_free)(cookie);
  }
  if (cookies) {
    F(g_list_free)(cookies);
  }
  query->done(query->context);
  free(query);
}

static void OnAllCookies(GObject* source, GAsyncResult* result, gpointer data) {
  OnCookies(source, result, data, true);
}

static void OnUrlCookies(GObject* source, GAsyncResult* result, gpointer data) {
  OnCookies(source, result, data, false);
}

// The cookies of the page's store for `url`, or all of them for NULL: `found` gets each, then `done` runs.
void oa_wv_page_cookies(oa_page_id id, const char* url, oa_cookie_found found, void (*done)(void*), void* context) {
  Page* page = FindPage(id);
  if (!page || (!url && !p_webkit_cookie_manager_get_all_cookies)) {
    done(context);
    return;
  }
  CookieQuery* query = malloc(sizeof *query);
  query->found = found;
  query->done = done;
  query->context = context;
  WebKitCookieManager* manager = CookiesOf(F(webkit_web_view_get_context)(page->view));
  if (url) {
    F(webkit_cookie_manager_get_cookies)(manager, url, NULL, OnUrlCookies, query);
  } else {
    F(webkit_cookie_manager_get_all_cookies)(manager, NULL, OnAllCookies, query);
  }
}
