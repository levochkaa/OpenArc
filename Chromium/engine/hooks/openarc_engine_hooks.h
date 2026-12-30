// OpenArc's hooks into Chrome's own code (Chromium/engine in the OpenArc repository). OpenArc's layer sets
// them before ChromeMain runs; Chrome never does, so nothing here changes Chrome on its own.
// Based on Cra's engine hooks (https://github.com/VictorKildahl/cra, MIT License).
#ifndef CHROME_BROWSER_OPENARC_ENGINE_HOOKS_H_
#define CHROME_BROWSER_OPENARC_ENGINE_HOOKS_H_

#include <memory>
#include <optional>
#include <string>

#include "base/functional/callback.h"
#include "base/memory/weak_ptr.h"
#include "base/strings/string_util.h"
#include "content/public/browser/javascript_dialog_manager.h"
#include "content/public/browser/media_stream_request.h"
#include "mojo/public/cpp/bindings/pending_remote.h"
#include "services/network/public/mojom/url_loader_factory.mojom-forward.h"
#include "ui/base/window_open_disposition.h"
#include "ui/gfx/native_ui_types.h"

class BrowserWindowInterface;
class ChromeBrowserMainExtraParts;
class NotificationPlatformBridge;
class GURL;

namespace blink {
class AssociatedInterfaceRegistry;
}
class RenderViewContextMenuBase;
namespace javascript_dialogs {
class TabModalDialogView;
}
namespace content {
struct ContextMenuParams;
class NavigationThrottleRegistry;
class RenderFrameHost;
class WebContents;
}
namespace network {
class URLLoaderFactoryBuilder;
}
namespace ui {
class MenuModel;
class SimpleMenuModel;
}
namespace input {
struct NativeWebKeyboardEvent;
}
namespace views {
class Widget;
}

namespace openarc {

// OpenArc's part of the browser process's start-up, added after Chrome's own parts.
using ExtraPartsFactory = std::unique_ptr<ChromeBrowserMainExtraParts> (*)();
inline ExtraPartsFactory g_extra_parts_factory = nullptr;

// OpenArc made NSApp, its delegate and its main menu before ChromeMain: Chrome's AppController and main menu are
// never made (chrome_browser_main_mac.mm, app_controller_mac.mm).
inline bool g_embedder_owns_app = false;

// A key press in one of OpenArc's pages, before the page (`unhandled` false) or after the page left it alone
// (true). 1: OpenArc used it, 0: it didn't, -1: not OpenArc's page, so Chrome's own handling runs
// (chrome/browser/ui/browser_web_contents_delegate).
using KeyEventHook = int (*)(content::WebContents* contents,
                             const input::NativeWebKeyboardEvent& event,
                             bool unhandled);
inline KeyEventHook g_key_event = nullptr;

// Element fullscreen (the Fullscreen API) for one of OpenArc's pages: OpenArc's window shows it, and Chrome's
// (never shown) window stays as it is. True when the page is OpenArc's.
using PageFullscreenHook = bool (*)(content::WebContents* contents, bool enter);
inline PageFullscreenHook g_page_fullscreen = nullptr;
// 1 or 0 while the page is OpenArc's and in or out of fullscreen, -1 for Chrome's own pages.
using PageIsFullscreenHook = int (*)(const content::WebContents* contents);
inline PageIsFullscreenHook g_page_is_fullscreen = nullptr;

// The link under the pointer in one of OpenArc's pages, empty when none. True when the page is OpenArc's.
using TargetURLHook = bool (*)(content::WebContents* contents, const GURL& url);
inline TargetURLHook g_target_url = nullptr;

// The loader of navigations to a scheme of OpenArc's own (openarc://), null for any other scheme
// (chrome/browser/chrome_content_browser_client.cc).
using SchemeLoaderFactoryHook = mojo::PendingRemote<network::mojom::URLLoaderFactory> (*)(const std::string& scheme);
inline SchemeLoaderFactoryHook g_scheme_loader_factory = nullptr;

// OpenArc's throttles for a navigation, after Chrome's own (chrome/browser/chrome_content_browser_client.cc).
using NavigationThrottlesHook = void (*)(content::NavigationThrottleRegistry& registry);
inline NavigationThrottlesHook g_navigation_throttles = nullptr;

// True for a page in one of OpenArc's windows. A popup or new window it opens becomes an OpenArc tab instead of a
// Chrome window (chrome/browser/ui/browser_web_contents_delegate), and its JavaScript dialogs count as foremost
// while OpenArc shows the page (chrome/browser/ui/javascript_dialogs). Its DevTools open in a window of their own,
// which OpenArc docks beside the page (chrome/browser/devtools).
using IsPageHook = bool (*)(const content::WebContents* contents);
inline IsPageHook g_is_page = nullptr;

// The foreground window and popup belong to the shell. An API request is
// distinct from a toolbar click, which may grant temporary tab permissions.
inline bool (*g_action_window_active)(content::WebContents*) = nullptr;
using ActionPopupHook = void (*)(content::WebContents*, const GURL&, base::OnceCallback<void(bool)>);
inline ActionPopupHook g_action_popup = nullptr;
inline bool (*g_extension_panel)(content::WebContents*, const GURL&, bool open, bool contextual) = nullptr;

// Windows and Linux: Chrome's own dialogs about a window (an extension's install, permission and removal prompts) name
// a Browser's window, which is hidden here, or none. The window of the page they show over instead; `parent` itself for
// any window of Chrome's that shows (components/constrained_window, chrome/browser/ui/extensions). The Mac's hidden
// windows ride on OpenArc's, so their dialogs are in sight there.
inline gfx::NativeWindow (*g_dialog_window)(gfx::NativeWindow parent) = nullptr;
// The page whose own window `window` is, null for any other.
inline content::WebContents* (*g_dialog_page)(gfx::NativeWindow window) = nullptr;

// A link one of OpenArc's pages opens somewhere other than itself (a shift-click, an Option-Command-click): true
// when OpenArc opened it (in Peek, in a small window) and Chrome drops it
// (chrome/browser/ui/browser_web_contents_delegate).
using PageOpenURLHook = bool (*)(content::WebContents* source,
                                 const GURL& url,
                                 WindowOpenDisposition disposition,
                                 bool user_gesture);
inline PageOpenURLHook g_page_open_url = nullptr;

// One of OpenArc's pages asks to be shown (window.focus() from another page, a notification click). True when the
// page is OpenArc's.
using PageActivateHook = bool (*)(content::WebContents* contents);
inline PageActivateHook g_page_activate = nullptr;

// Something the address bar shows changed outside a navigation, such as another page writing into a page's first,
// empty document while its address is still loading (content::InvalidateTypes in `flags`).
using PageNavigationStateHook = void (*)(content::WebContents* contents, unsigned flags);
inline PageNavigationStateHook g_page_navigation_state = nullptr;

// A page's beforeunload answered as its tab closes: `proceed` false keeps the page and its tab.
using PageBeforeUnloadHook = void (*)(content::WebContents* contents, bool proceed);
inline PageBeforeUnloadHook g_page_before_unload = nullptr;

// A tab the extension APIs skip: the blank tab that holds a hidden window open, which is no page of OpenArc's
// (chrome/browser/extensions/api/tabs).
using HiddenFromExtensionsHook = bool (*)(const content::WebContents* contents);
inline HiddenFromExtensionsHook g_hidden_from_extensions = nullptr;

// OpenArc lists and shows downloads itself: Chrome's download button, its started animation and its bubble never
// show in the hidden windows, where the bubble came up over OpenArc's window as a window of its own
// (chrome/browser/download/bubble).
inline bool g_downloads_ui_off = false;

// A page's getDisplayMedia(): OpenArc's own screen share picker answers it, as on CEF. True when it took
// `callback` (chrome/browser/ui/browser_web_contents_delegate).
using DisplayMediaRequestHook = bool (*)(content::WebContents* contents,
                                         const content::MediaStreamRequest& request,
                                         content::MediaResponseCallback& callback);
inline DisplayMediaRequestHook g_display_media_request = nullptr;

// A page that sizes itself to its content (an extension's popup) took a new size.
using PageAutoResizeHook = void (*)(content::WebContents* contents, int width, int height);
inline PageAutoResizeHook g_page_auto_resize = nullptr;

// The loaders of a frame's requests (`navigation` false) or of its child frames' navigations (true): OpenArc's
// built-in blocker joins them, ahead of Chrome's own (chrome/browser/chrome_content_browser_client.cc).
using URLLoaderFactoryHook = void (*)(content::RenderFrameHost* frame,
                                      bool navigation,
                                      network::URLLoaderFactoryBuilder& builder);
inline URLLoaderFactoryHook g_url_loader_factory = nullptr;

// The interfaces a frame's renderer may bind, after Chrome's own: OpenArc's page bridge
// (chrome/browser/chrome_content_browser_client_receiver_bindings.cc).
using FrameInterfacesHook = void (*)(content::RenderFrameHost& frame, blink::AssociatedInterfaceRegistry& registry);
inline FrameInterfacesHook g_frame_interfaces = nullptr;

// A passkey request of one of OpenArc's pages may also be answered by passkeys the app asks for elsewhere: true shows
// "Use a different passkey" beside this browser's own. `chosen`: the person chose it, and the request ends
// (chrome/browser/webauthn/authenticator_request_dialog_controller.cc).
using OtherPasskeysHook = bool (*)(content::RenderFrameHost& frame, bool chosen);
inline OtherPasskeysHook g_other_passkeys = nullptr;
// Chrome's label for this browser's own passkeys ("Your Chrome profile") with OpenArc's name; "Chromu" is the name
// declined in Czech, Slovak and Slovenian.
inline std::u16string NamedOpenArc(std::u16string label) {
  base::ReplaceFirstSubstringAfterOffset(&label, 0, u"Chromu", u"OpenArc");
  base::ReplaceFirstSubstringAfterOffset(&label, 0, u"Chrome", u"OpenArc");
  return label;
}

// A context menu asked for in one of OpenArc's pages: true when OpenArc shows it, and Chrome shows none
// (chrome/browser/ui/browser_web_contents_delegate).
using PageContextMenuHook = bool (*)(content::RenderFrameHost& frame, const content::ContextMenuParams& params);
inline PageContextMenuHook g_page_context_menu = nullptr;

// The Mac context menu of one of OpenArc's pages, as OpenArc's app lays it out: a menu of its own items and of
// Chrome's (whose commands still run in Chrome's menu, `chrome_delegate`), shown instead of Chrome's `chrome_menu`, or
// null for Chrome's own (chrome/browser/ui/cocoa/renderer_context_menu/render_view_context_menu_mac_cocoa.mm).
using PageContextMenuModelHook = std::unique_ptr<ui::MenuModel> (*)(content::WebContents* contents,
                                                                   const content::ContextMenuParams& params,
                                                                   ui::SimpleMenuModel& chrome_menu,
                                                                   RenderViewContextMenuBase& chrome_delegate);
inline PageContextMenuModelHook g_page_context_menu_model = nullptr;

// A JavaScript dialog (alert, confirm, prompt) of one of OpenArc's pages: OpenArc's view of it, which takes the
// callbacks, or null for Chrome's own (chrome/browser/ui/views/javascript_tab_modal_dialog_view_views.cc).
using PageDialogHook = base::WeakPtr<javascript_dialogs::TabModalDialogView> (*)(
    content::WebContents* contents,
    content::WebContents* alerting_contents,
    content::JavaScriptDialogType type,
    const std::u16string& message,
    const std::u16string& default_prompt,
    content::JavaScriptDialogManager::DialogClosedCallback& callback,
    base::OnceClosure& closed_callback);
inline PageDialogHook g_page_dialog = nullptr;

// A page's beforeunload dialog, which its tab-modal dialog manager hands to the app-modal one: true when OpenArc
// shows it and took `callback`, false for Chrome's own (components/javascript_dialogs/tab_modal_dialog_manager.cc).
using PageBeforeUnloadDialogHook = bool (*)(content::WebContents* contents,
                                            bool is_reload,
                                            content::JavaScriptDialogManager::DialogClosedCallback& callback);
inline PageBeforeUnloadDialogHook g_page_before_unload_dialog = nullptr;

// An HTTP sign-in prompt for one of OpenArc's pages: the id of OpenArc's own prompt, which answers through `answer`
// (no username: Cancel), or 0 for Chrome's own. Chrome closing it reports through g_page_login_closed
// (chrome/browser/ui/views/login_handler_views.cc).
using PageLoginAnswer = base::OnceCallback<void(std::optional<std::u16string> username, std::u16string password)>;
using PageLoginPromptHook = uint64_t (*)(content::WebContents* contents,
                                         const std::u16string& authority,
                                         const std::u16string& explanation,
                                         PageLoginAnswer answer);
inline PageLoginPromptHook g_page_login_prompt = nullptr;
using PageLoginClosedHook = void (*)(uint64_t prompt);
inline PageLoginClosedHook g_page_login_closed = nullptr;

// Windows and Linux: the bridge that shows sites' notifications, in place of the system's (Windows' toasts through
// Chrome's activator, the desktop's notification server) or Chrome's own popups: OpenArc's shell posts them as the
// system's own, under OpenArc's name (chrome/browser/notifications/notification_platform_bridge_delegator.cc).
inline NotificationPlatformBridge* g_notification_bridge = nullptr;

// Chrome is about to show the Developer Tools window `devtools` of `inspected`: OpenArc docks it beside the page
// before it is on screen (chrome/browser/devtools/devtools_window.cc).
using DevToolsWillShowHook = void (*)(content::WebContents* inspected, BrowserWindowInterface* devtools);
inline DevToolsWillShowHook g_devtools_will_show = nullptr;

// The frontend `frontend` of the Developer Tools of `inspected` has loaded: tools OpenArc docks show their close
// button (chrome/browser/devtools/devtools_window.cc).
using DevToolsLoadedHook = void (*)(content::WebContents* inspected, content::WebContents* frontend);
inline DevToolsLoadedHook g_devtools_loaded = nullptr;

// Windows and Linux: a Picture in Picture window whose controls OpenArc's shell draws over it, as the Mac app does
// (chrome/browser/ui/views/overlay/video_overlay_window_views.cc). What it plays and offers:
struct PictureInPictureState {
  bool visible = false;
  // The window went: the last state.
  bool closed = false;
  bool playing = false;
  bool ended = false;
  bool play_pause = false;
  bool playback_controls = true;
  bool live = false;
  bool muted = false;
  bool mute_control = false;
  bool previous_track = false;
  bool next_track = false;
  bool skip_ad = false;
  bool microphone = false;
  bool microphone_muted = false;
  bool camera = false;
  bool camera_on = false;
  bool hang_up = false;
  // The origin stays on screen until the window has been used.
  bool title_required = false;
  // Chrome's own prompt (automatic Picture in Picture) takes the clicks.
  bool prompt_shown = false;
  double position = 0;
  double duration = 0;
  double rate = 0;
  // From 0 to 1, or negative while unknown.
  double volume = -1;
  std::u16string source_title;
  int natural_width = 0;
  int natural_height = 0;
};
// A command from the shell's controls ("attach", which hides Chrome's own for good, then "playPause", "seekBy",
// "seekTo", "previousTrack", "nextTrack", "skipAd", "toggleMicrophone", "toggleCamera", "hangUp", "toggleMute",
// "setVolume", "backToTab", "minimize", "close", "refresh"), with its number when it has one.
using PictureInPictureCommand = base::RepeatingCallback<void(const std::string& command, double value)>;
// The window opened: true when OpenArc draws its controls and takes `command`; its states follow, the first soon.
using PictureInPictureOpenedHook = bool (*)(views::Widget* window, PictureInPictureCommand command);
inline PictureInPictureOpenedHook g_picture_in_picture_opened = nullptr;
// What the window plays changed, or it went (`closed`, after which it reports nothing).
using PictureInPictureStateHook = void (*)(views::Widget* window, const PictureInPictureState& state);
inline PictureInPictureStateHook g_picture_in_picture_state = nullptr;

}  // namespace openarc

#endif  // CHROME_BROWSER_OPENARC_ENGINE_HOOKS_H_
