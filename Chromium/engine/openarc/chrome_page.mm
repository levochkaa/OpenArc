// OpenArc's pages on Chrome's framework. Based on Cra's engine bridge
// (https://github.com/VictorKildahl/cra, MIT License).
//
// Shape: one hidden Chrome Browser per profile holds that profile's pages as background tabs, behind a blank
// first tab that keeps the Browser open while OpenArc has no page in it. Each of OpenArc's pages carries
// views::OpenArcHostedPageKey, so Chrome's (never shown) window never attaches its view
// (patches/hosted-pages.patch); OpenArc puts the view in its own windows. Chrome's tab helpers (favicons, find,
// zoom, permissions, autofill, passkeys, extensions) attach to the pages as they do to Chrome's own tabs.

#import "openarc/chrome_page.h"

#import <QuartzCore/QuartzCore.h>
#include <objc/runtime.h>

#include <algorithm>
#include <map>
#include <memory>
#include <optional>
#include <set>
#include <string>
#include <vector>

#include "base/apple/foundation_util.h"
#include "base/functional/bind.h"
#include "base/json/json_writer.h"
#include "base/memory/raw_ptr.h"
#include "base/memory/weak_ptr.h"
#include "base/process/kill.h"
#include "base/strings/sys_string_conversions.h"
#include "base/strings/utf_string_conversions.h"
#include "base/task/single_thread_task_runner.h"
#include "base/values.h"
#include "chrome/browser/browser_process.h"
#include "chrome/browser/content_settings/host_content_settings_map_factory.h"
#include "chrome/browser/download/download_prefs.h"
#include "chrome/browser/devtools/devtools_toggle_action.h"
#include "chrome/browser/devtools/devtools_window.h"
#include "chrome/browser/lifetime/browser_shutdown.h"
#include "chrome/browser/openarc_engine_hooks.h"
#include "chrome/browser/openarc_permission_hooks.h"
#include "chrome/browser/printing/print_view_manager_common.h"
#include "components/media_router/browser/media_router_dialog_controller.h"
#include "components/media_router/browser/media_router_metrics.h"
#include "chrome/browser/profiles/profile.h"
#include "chrome/browser/profiles/profile_manager.h"
#include "chrome/browser/ssl/chrome_security_state_util.h"
#include "chrome/browser/ui/browser_window/public/browser_window_interface.h"
#include "chrome/browser/ui/browser_window/public/create_browser_window.h"
#include "chrome/browser/ui/browser_window/public/global_browser_collection.h"
#include "chrome/browser/ui/tabs/tab_enums.h"
#include "chrome/browser/ui/tabs/tab_muted_utils.h"
#include "chrome/browser/media/webrtc/media_capture_devices_dispatcher.h"
#include "chrome/browser/media/webrtc/media_stream_capture_indicator.h"
#include "chrome/browser/translate/chrome_translate_client.h"
#include "chrome/browser/ui/tabs/tab_strip_model.h"
#include "components/language_detection/core/constants.h"
#include "components/translate/core/browser/language_state.h"
#include "components/translate/core/browser/translate_manager.h"
#include "chrome/browser/ui/views/extensions/extension_keybinding_registry_views.h"
#include "chrome/browser/ui/tabs/tab_strip_model_observer.h"
#include "chrome/browser/webdata_services/web_data_service_factory.h"
#include "chrome/browser/webauthn/chrome_authenticator_request_delegate_mac.h"
#include "chrome/browser/webauthn/chrome_web_authentication_delegate.h"
#include "chrome/common/chrome_constants.h"
#include "chrome/common/chrome_isolated_world_ids.h"
#include "components/autofill/core/browser/openarc_autofill_hooks.h"
#include "components/autofill/core/browser/webdata/autofill_webdata_service.h"
#include "components/content_settings/core/browser/host_content_settings_map.h"
#include "components/content_settings/core/common/content_settings.h"
#include "components/content_settings/core/common/content_settings_types.h"
#include "components/download/public/common/download_item.h"
#include "components/favicon/content/content_favicon_driver.h"
#include "components/favicon/core/favicon_driver_observer.h"
#include "components/find_in_page/find_result_observer.h"
#include "components/find_in_page/find_tab_helper.h"
#include "components/find_in_page/find_types.h"
#include "components/input/native_web_keyboard_event.h"
#include "components/keyed_service/core/service_access_type.h"
#include "components/password_manager/content/browser/openarc_password_hooks.h"
#include "components/tabs/public/tab_interface.h"
#include "components/viz/common/frame_sinks/copy_output_result.h"
#include "components/zoom/zoom_controller.h"
#include "content/public/browser/browser_context.h"
#include "content/public/browser/download_item_utils.h"
#include "content/public/browser/download_manager.h"
#include "content/public/browser/desktop_media_id.h"
#include "content/public/browser/invalidate_type.h"
#include "content/public/browser/media_stream_request.h"
#include "content/public/browser/save_page_type.h"
#include "content/public/browser/storage_partition.h"
#include "content/public/browser/visibility.h"
#include "content/public/browser/global_routing_id.h"
#include "content/public/browser/media_player_id.h"
#include "content/public/browser/media_session.h"
#include "content/public/browser/navigation_controller.h"
#include "content/public/browser/navigation_details.h"
#include "content/public/browser/navigation_entry.h"
#include "content/public/browser/navigation_handle.h"
#include "content/public/browser/navigation_throttle.h"
#include "content/public/browser/navigation_throttle_registry.h"
#include "content/public/browser/render_frame_host.h"
#include "content/public/browser/render_process_host.h"
#include "content/public/browser/render_widget_host.h"
#include "content/public/browser/render_widget_host_view.h"
#include "content/public/browser/ssl_status.h"
#include "content/public/browser/web_contents.h"
#include "content/public/browser/web_contents_observer.h"
#include "content/public/common/isolated_world_ids.h"
#include "device/fido/mac/credential_store.h"
#include "device/fido/public/public_key_credential_descriptor.h"
#include "net/cert/x509_certificate.h"
#include "net/cert/x509_util.h"
#include "net/cookies/canonical_cookie.h"
#include "net/cookies/cookie_options.h"
#include "services/network/public/mojom/cookie_manager.mojom.h"
#include "third_party/blink/public/common/input/web_input_event.h"
#include "third_party/blink/public/mojom/favicon/favicon_url.mojom.h"
#include "third_party/skia/include/core/SkBitmap.h"
#include "ui/base/base_window.h"
#include "ui/base/page_transition_types.h"
#include "ui/compositor/compositor.h"
#include "ui/gfx/codec/png_codec.h"
#include "ui/gfx/geometry/rect.h"
#include "ui/gfx/image/image.h"
#include "ui/views/controls/webview/openarc_hosted_page.h"
#include "ui/views/view.h"
#include "ui/views/widget/widget.h"
#include "ui/content_accelerators/accelerator_util.h"
#include "url/gurl.h"
#include "url/origin.h"
#include "url/url_constants.h"

#include "openarc/active_downloads.h"
#include "openarc/display_share.h"
#include "openarc/page_bridge.h"
#include "openarc/page_session.h"
#include "openarc/permission_prompt.h"
#include "openarc/tab_pages.h"

@interface OpenArcChromePage ()
- (void)adoptContents:(content::WebContents*)contents;
- (content::WebContents*)contents;
- (void)pageTitleChanged;
- (void)pageAddressChanged;
- (void)pageAddressChangedShowingBlank;
- (void)pageDocumentStarted:(content::RenderFrameHost*)frame;
- (void)pageLoadingChanged;
- (void)pageSecurityChanged;
- (void)pageFavicon:(NSString*)urlString;
- (void)pageFindResult:(const find_in_page::FindNotificationDetails&)details;
- (void)pageMediaChanged;
- (void)pagePictureInPictureChanged:(BOOL)active;
- (void)pageFocused;
- (void)pageRenderProcessGone:(int)status;
- (void)pageDestroyed;
- (void)applyAutoResize;
- (BOOL)isExtensionPage;
- (void)pageCloseCanceled;
- (void)reportDownload:(NSDictionary<NSString*, id>*)info;
@end

namespace {

NSString* NS(const std::string& text) {
  return base::SysUTF8ToNSString(text);
}

std::string UTF8(NSString* text) {
  return text ? base::SysNSStringToUTF8(text) : std::string();
}

// Pages by their contents, for the hooks, which Chrome calls with contents.
std::map<content::WebContents*, OpenArcChromePage* __weak>& PagesByContents() {
  static auto* pages = new std::map<content::WebContents*, OpenArcChromePage* __weak>();
  return *pages;
}

OpenArcChromePage* PageFor(const content::WebContents* contents) {
  auto it = PagesByContents().find(const_cast<content::WebContents*>(contents));
  return it == PagesByContents().end() ? nil : it->second;
}

// The last page shown or focused in each profile, for extension actions and the tabs they open.
std::map<content::BrowserContext*, OpenArcChromePage* __weak>& LastPages() {
  static auto* pages = new std::map<content::BrowserContext*, OpenArcChromePage* __weak>();
  return *pages;
}

// The page that took the focus last (pageFocused).
OpenArcChromePage* __weak g_last_focused_page = nil;

bool g_quitting = false;
// Set while OpenArc adds a page of its own to a host's tab strip, so the host doesn't take it for a popup.
bool g_adding_own_page = false;

void Later(base::OnceClosure task) {
  base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(FROM_HERE, std::move(task));
}

// A Browser's window that holds OpenArc's pages: never seen, never clicked, never captured, never key or main.
// It follows the OpenArc window in use as a child window of the same frame, so what Chrome anchors to it (a
// JavaScript dialog, an extension's popup, a permission bubble) shows over OpenArc's window.
NSHashTable<NSWindow*>* g_host_windows = nil;

// Gives a window class its own implementation of a method, built from the one it answers with now. A method the
// class only inherits is added to it, so NSWindow and Chrome's other window classes keep theirs.
void ReplaceWindowMethod(Class cls, SEL selector, id (^make)(IMP original, SEL selector)) {
  Method method = class_getInstanceMethod(cls, selector);
  if (!method) {
    return;
  }
  IMP replacement = imp_implementationWithBlock(make(method_getImplementation(method), selector));
  if (!class_addMethod(cls, selector, replacement, method_getTypeEncoding(method))) {
    method_setImplementation(method, replacement);
  }
}

// The hidden windows' one title, whatever Chrome's active tab is: tools that list windows (an automated check, a
// window switcher) can tell them from OpenArc's own.
NSString* const kHostWindowTitle = @"OpenArc Engine Host";

void MakeHostWindow(NSWindow* window) {
  if (!window) {
    return;
  }
  window.alphaValue = 0;
  window.ignoresMouseEvents = YES;
  // A transparent window that ignores mouse events still gets its tracking areas' moves and enters, so
  // Chrome's views under the pointer (a tab and its hover card) would react to it over OpenArc's window.
  NSView* content = window.contentView;
  for (NSTrackingArea* area in content.trackingAreas) {
    [content removeTrackingArea:area];
  }
  window.sharingType = NSWindowSharingNone;
  window.animationBehavior = NSWindowAnimationBehaviorNone;
  // Out of the Window menu, ⌘` and Mission Control: the window is OpenArc's machinery, not a window of its own.
  window.excludedFromWindowsMenu = YES;
  NSWindowCollectionBehavior behavior = window.collectionBehavior;
  behavior &= ~(NSWindowCollectionBehaviorFullScreenPrimary | NSWindowCollectionBehaviorFullScreenAllowsTiling);
  behavior |= NSWindowCollectionBehaviorFullScreenAuxiliary | NSWindowCollectionBehaviorIgnoresCycle |
              NSWindowCollectionBehaviorTransient;
  window.collectionBehavior = behavior;
  if (!g_host_windows) {
    g_host_windows = [NSHashTable weakObjectsHashTable];
  }
  // Once per class: Chrome's window class answers NO for the host windows, and they ignore mouse events for good,
  // whatever Chrome sets later.
  static NSMutableSet<NSString*>* patched = [NSMutableSet set];
  Class cls = [window class];
  if (![patched containsObject:NSStringFromClass(cls)]) {
    [patched addObject:NSStringFromClass(cls)];
    using BoolIMP = BOOL (*)(id, SEL);
    for (NSString* name in @[ @"canBecomeKeyWindow", @"canBecomeMainWindow" ]) {
      ReplaceWindowMethod(cls, NSSelectorFromString(name), ^id(IMP imp, SEL selector) {
        BoolIMP original = reinterpret_cast<BoolIMP>(imp);
        return ^BOOL(id me) {
          return [g_host_windows containsObject:me] ? NO : original(me, selector);
        };
      });
    }
    ReplaceWindowMethod(cls, @selector(setTitle:), ^id(IMP imp, SEL selector) {
      using SetTitleIMP = void (*)(id, SEL, NSString*);
      SetTitleIMP original = reinterpret_cast<SetTitleIMP>(imp);
      return ^(id me, NSString* title) {
        original(me, selector, [g_host_windows containsObject:me] ? kHostWindowTitle : title);
      };
    });
    // Only the setter: the getter keeps reporting the window's real state.
    ReplaceWindowMethod(cls, @selector(setIgnoresMouseEvents:), ^id(IMP imp, SEL selector) {
      using SetIMP = void (*)(id, SEL, BOOL);
      SetIMP original = reinterpret_cast<SetIMP>(imp);
      return ^(id me, BOOL ignores) {
        original(me, selector, [g_host_windows containsObject:me] ? YES : ignores);
      };
    });
  }
  [g_host_windows addObject:window];
  window.title = kHostWindowTitle;
}

// Marks the blank tab of a hidden window, which extensions don't see.
const int kPlaceholderKey = 0;

bool HiddenFromExtensions(const content::WebContents* contents) {
  return contents && contents->GetUserData(&kPlaceholderKey);
}

// The hidden Browser that holds a profile's pages, and what arrives in it that OpenArc didn't put there: a page's
// popup or a link opened in a new tab, which becomes an OpenArc tab through the opener's delegate.
class PageHost : public TabStripModelObserver {
 public:
  explicit PageHost(BrowserWindowInterface* browser) : browser_(browser) {
    // Never navigated, so the blank page has no renderer process.
    std::unique_ptr<content::WebContents> blank =
        content::WebContents::Create(content::WebContents::CreateParams(browser->GetProfile()));
    placeholder_ = blank.get();
    blank->SetUserData(&kPlaceholderKey, std::make_unique<base::SupportsUserData::Data>());
    browser->GetTabStripModel()->AppendWebContents(std::move(blank), /*foreground=*/true);
    browser->GetTabStripModel()->AddObserver(this);
    MakeHostWindow(window());
    StopDrawing();
    ForgetFormHistory(browser->GetProfile());
  }

  // Chrome keeps no typed field values for OpenArc's pages (g_form_history_off); those it kept before go.
  static void ForgetFormHistory(Profile* profile) {
    if (scoped_refptr<autofill::AutofillWebDataService> data =
            WebDataServiceFactory::GetAutofillWebDataForProfile(profile, ServiceAccessType::EXPLICIT_ACCESS)) {
      data->RemoveFormElementsAddedBetween(base::Time(), base::Time::Max());
    }
  }

  // The window is never seen, but on screen (a bubble Chrome anchors to it, an extension's popup, only shows over
  // a window that is), and its compositor drew for it: the GPU process's display link ticked at idle. Chrome's
  // macOS widgets set their compositor's visibility only with the NotifyCompositorOf* features, off, so it stays
  // hidden. The bubbles are windows with compositors of their own. Based on Cra (MIT License).
  void StopDrawing() {
    NSWindow* hidden = window();
    views::Widget* widget = hidden ? views::Widget::GetWidgetForNativeWindow(gfx::NativeWindow(hidden)) : nullptr;
    if (ui::Compositor* compositor = widget ? widget->GetCompositor() : nullptr) {
      compositor->SetVisible(false);
    }
  }

  BrowserWindowInterface* browser() { return browser_; }

  NSWindow* window() {
    return browser_ ? browser_->GetWindow()->GetNativeWindow().GetNativeNSWindow() : nil;
  }

  // Rides along with the OpenArc window of the page in use, as a child of the same frame.
  void FollowWindow(NSWindow* openarc) {
    NSWindow* hidden = window();
    if (!hidden || !openarc || hidden == openarc) {
      return;
    }
    if (hidden.parentWindow != openarc) {
      [hidden.parentWindow removeChildWindow:hidden];
      [openarc addChildWindow:hidden ordered:NSWindowAbove];
      StopDrawing();
    }
    if (!NSEqualRects(hidden.frame, openarc.frame)) {
      [hidden setFrame:openarc.frame display:NO];
    }
  }

  // The page OpenArc shows in use, which Chrome's active tab follows (activateInChrome).
  void SetShown(content::WebContents* contents) { shown_ = contents->GetWeakPtr(); }

  // An extension's page became Chrome's active tab before its address told it apart (a popup starts blank).
  void ReleaseActiveExtensionPage(content::WebContents* contents) {
    if (browser_ && browser_->GetTabStripModel()->GetActiveWebContents() == contents) {
      Later(base::BindOnce(&PageHost::Reactivate, base::Unretained(this), shown_, contents->GetWeakPtr()));
    }
  }

  void KeepPlaceholderActive() {
    TabStripModel* tabs = browser_->GetTabStripModel();
    int index = tabs->GetIndexOfWebContents(placeholder_);
    if (index != TabStripModel::kNoTab && tabs->active_index() != index) {
      tabs->ActivateTabAt(index);
    }
  }

  // Takes the page out of the tab strip and destroys it, without its unload handlers.
  void Destroy(content::WebContents* contents) {
    TabStripModel* tabs = browser_ ? browser_->GetTabStripModel() : nullptr;
    int index = tabs ? tabs->GetIndexOfWebContents(contents) : TabStripModel::kNoTab;
    if (index == TabStripModel::kNoTab) {
      return;
    }
    tabs->DetachAndDeleteWebContentsAt(index);
  }

  void OnTabStripModelChanged(TabStripModel* model,
                              const TabStripModelChange& change,
                              const TabStripSelectionChange& selection) override {
    // An extension's own page (its action popup, its side panel) is never Chrome's active tab: extensions take the
    // active tab for the page the user is on. Whatever made it active, the page before it takes it back.
    if (selection.active_tab_changed() && selection.new_contents && IsExtensionPageContents(selection.new_contents)) {
      base::WeakPtr<content::WebContents> previous = shown_;
      if (!previous && selection.old_contents && !IsExtensionPageContents(selection.old_contents)) {
        previous = selection.old_contents->GetWeakPtr();
      }
      Later(base::BindOnce(&PageHost::Reactivate, base::Unretained(this), previous,
                           selection.new_contents->GetWeakPtr()));
    }
    if (change.type() != TabStripModelChange::kInserted || g_adding_own_page) {
      return;
    }
    for (const auto& inserted : change.GetInsert()->contents) {
      content::WebContents* page = inserted.contents;
      if (page == placeholder_ || PageFor(page)) {
        continue;
      }
      content::WebContents* opener = nullptr;
      if (content::RenderFrameHost* frame = page->GetOpener()) {
        opener = content::WebContents::FromRenderFrameHost(frame);
      }
      if (!opener) {
        if (tabs::TabInterface* tab = model->GetOpenerOfTabAt(inserted.index)) {
          opener = tab->GetContents();
        }
      }
      bool background = model->GetActiveWebContents() != page;
      Later(base::BindOnce(&PageHost::Adopt, base::Unretained(this), page->GetWeakPtr(),
                           opener ? opener->GetWeakPtr() : base::WeakPtr<content::WebContents>(), background));
    }
  }

  void OnTabStripModelDestroyed(TabStripModel* model) override;

 private:
  static bool IsExtensionPageContents(content::WebContents* contents) {
    OpenArcChromePage* page = PageFor(contents);
    return page && page.isExtensionPage;
  }

  void Reactivate(base::WeakPtr<content::WebContents> previous, base::WeakPtr<content::WebContents> extension_page) {
    if (!previous || !extension_page || !browser_) {
      return;
    }
    TabStripModel* tabs = browser_->GetTabStripModel();
    int index = tabs->GetIndexOfWebContents(previous.get());
    if (index != TabStripModel::kNoTab && tabs->GetActiveWebContents() == extension_page.get()) {
      tabs->ActivateTabAt(index);
    }
  }

  // A page of OpenArc's in this profile for a tab nothing of OpenArc's opened: the one OpenArc shows in use, or
  // else the latest one. Not `opened` itself, and not an extension's own page.
  OpenArcChromePage* OpenPageBeside(content::WebContents* opened) {
    auto usable = [&](content::WebContents* contents) -> OpenArcChromePage* {
      if (!contents || contents == opened || contents == placeholder_) {
        return nil;
      }
      OpenArcChromePage* page = PageFor(contents);
      return page.delegate && !page.isExtensionPage ? page : nil;
    };
    if (OpenArcChromePage* shown = usable(shown_.get())) {
      return shown;
    }
    TabStripModel* tabs = browser_->GetTabStripModel();
    for (int index = tabs->count() - 1; index >= 0; --index) {
      if (OpenArcChromePage* page = usable(tabs->GetWebContentsAt(index))) {
        return page;
      }
    }
    return nil;
  }

  void Adopt(base::WeakPtr<content::WebContents> page, base::WeakPtr<content::WebContents> opener, bool background) {
    if (!page || !browser_) {
      return;
    }
    if (!background) {
      KeepPlaceholderActive();
    }
    OpenArcChromePage* from = opener ? PageFor(opener.get()) : nil;
    if (!from && opener) {
      // A link a page's DevTools opened (a source's address) is a tab from the page they inspect.
      if (DevToolsWindow* devtools = DevToolsWindow::AsDevToolsWindow(opener.get())) {
        from = PageFor(devtools->GetInspectedWebContents());
      }
    }
    if (!from) {
      // No page of OpenArc's opened it (an extension's chrome.tabs.create): the profile's last page takes it.
      auto last = LastPages().find(page->GetBrowserContext());
      from = last == LastPages().end() ? nil : last->second;
    }
    if (!from.delegate) {
      // That page has closed and none took the keyboard since (OpenArc behind another app, an agent's tab closed):
      // a page of the profile that is still open takes it, as on Windows and Linux (embed_page.cc).
      from = OpenPageBeside(page.get());
    }
    id<BrowserChromePageDelegate> delegate = from.delegate;
    if (!delegate) {
      Destroy(page.get());
      return;
    }
    OpenArcChromePage* opened = [[OpenArcChromePage alloc] initWithURLString:@""
                                                                  profilePath:nil
                                                                    ephemeral:NO
                                                                     delegate:nil];
    [opened adoptContents:page.get()];
    [delegate chromePage:from didOpenPage:opened inBackground:background];
  }

  raw_ptr<BrowserWindowInterface> browser_;
  raw_ptr<content::WebContents> placeholder_ = nullptr;
  base::WeakPtr<content::WebContents> shown_;
};

std::map<Profile*, PageHost*>& Hosts() {
  static auto* hosts = new std::map<Profile*, PageHost*>();
  return *hosts;
}

void PageHost::OnTabStripModelDestroyed(TabStripModel* model) {
  for (auto it = Hosts().begin(); it != Hosts().end(); ++it) {
    if (it->second == this) {
      Hosts().erase(it);
      break;
    }
  }
  browser_ = nullptr;
  placeholder_ = nullptr;
}

PageHost* HostOf(content::WebContents* contents) {
  for (auto& [profile, host] : Hosts()) {
    if (host->browser() &&
        host->browser()->GetTabStripModel()->GetIndexOfWebContents(contents) != TabStripModel::kNoTab) {
      return host;
    }
  }
  return nullptr;
}

PageHost* HostFor(Profile* profile) {
  auto it = Hosts().find(profile);
  if (it != Hosts().end() && it->second->browser() && !it->second->browser()->IsDeleteScheduled()) {
    return it->second;
  }
  if (it != Hosts().end()) {
    Hosts().erase(it);
  }
  if (g_quitting || browser_shutdown::IsTryingToQuit() || browser_shutdown::HasShutdownStarted()) {
    return nullptr;
  }
  BrowserWindowCreateParams params(*profile, false);
  // OpenArc keeps its own session: Chrome's session service neither records nor restores the hidden windows,
  // which would bring old pages back into them at launch.
  params.omit_from_session_restore = true;
  params.should_trigger_session_restore = false;
  BrowserWindowInterface* browser = CreateBrowserWindow(std::move(params));
  if (!browser) {
    return nullptr;
  }
  if (views::Widget* widget = views::Widget::GetWidgetForNativeWindow(browser->GetWindow()->GetNativeWindow())) {
    widget->SetNativeWindowProperty(views::kOpenArcPageHostWindow, widget);
    // Chrome adds the content view's tracking area again when the window moves or changes level; its views
    // take no mouse event either way, so nothing in the window hovers.
    widget->GetRootView()->SetCanProcessEventsWithinSubtree(false);
  }
  auto* host = new PageHost(browser);
  Hosts()[profile] = host;
  return host;
}

// A private profile lives while a private page does, as Chrome's incognito profile lives while one of its windows
// does: once the last one goes, its hidden window closes, and Chrome destroys the profile with its cookies, storage
// and cache. Its blank tab alone would keep it until OpenArc quits.
void ReleaseIdlePrivateHost(base::WeakPtr<Profile> profile) {
  if (!profile || !profile->IsOffTheRecord() || g_quitting || browser_shutdown::IsTryingToQuit() ||
      browser_shutdown::HasShutdownStarted()) {
    return;
  }
  for (const auto& [contents, page] : PagesByContents()) {
    if (contents->GetBrowserContext() == profile.get()) {
      return;
    }
  }
  auto it = Hosts().find(profile.get());
  if (it == Hosts().end() || !it->second->browser() || it->second->browser()->IsDeleteScheduled()) {
    return;
  }
  BrowserWindowInterface* browser = it->second->browser();
  Hosts().erase(it);
  browser->GetWindow()->Close();
}

void ReleaseIdlePrivateHostLater(content::WebContents* contents) {
  Profile* profile = Profile::FromBrowserContext(contents->GetBrowserContext());
  if (profile->IsOffTheRecord()) {
    Later(base::BindOnce(&ReleaseIdlePrivateHost, profile->GetWeakPtr()));
  }
}

base::FilePath ProfileDir(NSString* profilePath) {
  ProfileManager* profiles = g_browser_process->profile_manager();
  if (profilePath.length) {
    return base::FilePath(UTF8(profilePath));
  }
  return profiles->user_data_dir().AppendASCII(chrome::kInitialProfile);
}

class PageObserver : public content::WebContentsObserver,
                     public favicon::FaviconDriverObserver,
                     public find_in_page::FindResultObserver {
 public:
  PageObserver(content::WebContents* contents, OpenArcChromePage* owner)
      : content::WebContentsObserver(contents), owner_(owner) {
    if (auto* favicons = favicon::ContentFaviconDriver::FromWebContents(contents)) {
      favicons->AddObserver(this);
      favicons_ = favicons;
    }
    if (auto* find = find_in_page::FindTabHelper::FromWebContents(contents)) {
      find->AddObserver(this);
      find_ = find;
    }
  }

  ~PageObserver() override {
    if (favicons_) {
      favicons_->RemoveObserver(this);
    }
    if (find_) {
      find_->RemoveObserver(this);
    }
  }

  bool audible() const { return audible_; }
  bool playing() const { return !playing_.empty(); }
  // Media that stopped and is still on the page, which the mini player can play again, as CEF reports it.
  bool paused() const { return playing_.empty() && !stopped_.empty(); }
  bool video() const { return !videos_.empty(); }

  // favicon::FaviconDriverObserver:
  void OnFaviconUpdated(favicon::FaviconDriver* driver,
                        NotificationIconType type,
                        const GURL& icon_url,
                        bool icon_url_changed,
                        const gfx::Image& image) override {
    if (type == NON_TOUCH_16_DIP && icon_url.is_valid()) {
      [owner_ pageFavicon:NS(icon_url.spec())];
    }
  }

  // The page's own icon links, or its site's /favicon.ico when it has none, as CEF's tabs report them; Chrome's
  // driver reports only an icon it loaded, so a page without one kept the previous page's.
  void DidUpdateFaviconURL(content::RenderFrameHost* frame,
                           const std::vector<blink::mojom::FaviconURLPtr>& candidates,
                           blink::mojom::FaviconUpdateReason reason) override {
    if (!frame->IsInPrimaryMainFrame()) {
      return;
    }
    for (const auto& icon : candidates) {
      if (icon->icon_type == blink::mojom::FaviconIconType::kFavicon && icon->icon_url.is_valid()) {
        [owner_ pageFavicon:NS(icon->icon_url.spec())];
        return;
      }
    }
  }

  // find_in_page::FindResultObserver:
  void OnFindResultAvailable(content::WebContents* contents) override {
    if (find_) {
      [owner_ pageFindResult:find_->find_result()];
    }
  }
  void OnFindTabHelperDestroyed(find_in_page::FindTabHelper* helper) override { find_ = nullptr; }

  // content::WebContentsObserver:
  void DidStartNavigation(content::NavigationHandle* handle) override {
    if (handle->IsInPrimaryMainFrame()) {
      [owner_ pageAddressChanged];
    }
  }
  void DidFinishNavigation(content::NavigationHandle* handle) override {
    if (handle->HasCommitted() && !handle->IsSameDocument() && !handle->IsErrorPage()) {
      [owner_ pageDocumentStarted:handle->GetRenderFrameHost()];
    }
    if (handle->IsInPrimaryMainFrame()) {
      [owner_ pageAddressChanged];
      [owner_ applyAutoResize];
      // A page Back or Forward restores from the back-forward cache sets no title, so TitleWasSet never comes.
      if (handle->HasCommitted()) {
        [owner_ pageTitleChanged];
      }
      [owner_ pageLoadingChanged];
    }
  }
  void NavigationEntryCommitted(const content::LoadCommittedDetails& details) override {
    [owner_ pageLoadingChanged];
  }
  void DidStartLoading() override { [owner_ pageLoadingChanged]; }
  void DidStopLoading() override { [owner_ pageLoadingChanged]; }
  void TitleWasSet(content::NavigationEntry* entry) override { [owner_ pageTitleChanged]; }
  void DidChangeVisibleSecurityState() override { [owner_ pageSecurityChanged]; }
  void OnAudioStateChanged(bool audible) override {
    audible_ = audible;
    [owner_ pageMediaChanged];
  }
  void MediaStartedPlaying(const MediaPlayerInfo& info, const content::MediaPlayerId& id) override {
    playing_.insert(id);
    stopped_.erase(id);
    if (info.has_video) {
      videos_.insert(id);
    }
    [owner_ pageMediaChanged];
  }
  void MediaStoppedPlaying(const MediaPlayerInfo& info,
                           const content::MediaPlayerId& id,
                           WebContentsObserver::MediaStoppedReason reason) override {
    playing_.erase(id);
    stopped_.insert(id);
    [owner_ pageMediaChanged];
  }
  void MediaDestroyed(const content::MediaPlayerId& id) override {
    playing_.erase(id);
    stopped_.erase(id);
    videos_.erase(id);
    [owner_ pageMediaChanged];
  }
  void MediaPictureInPictureChanged(bool is_picture_in_picture) override {
    [owner_ pagePictureInPictureChanged:is_picture_in_picture];
  }
  void OnWebContentsFocused(content::RenderWidgetHost* widget) override { [owner_ pageFocused]; }

  void PrimaryMainFrameRenderProcessGone(base::TerminationStatus status) override {
    [owner_ pageRenderProcessGone:static_cast<int>(status)];
  }
  void WebContentsDestroyed() override { [owner_ pageDestroyed]; }

 private:
  OpenArcChromePage* __weak owner_;
  raw_ptr<favicon::ContentFaviconDriver> favicons_ = nullptr;
  raw_ptr<find_in_page::FindTabHelper> find_ = nullptr;
  bool audible_ = false;
  std::set<content::MediaPlayerId> playing_;
  std::set<content::MediaPlayerId> stopped_;
  std::set<content::MediaPlayerId> videos_;
};

// Keys in OpenArc's pages (patches/browser-delegate.patch): the app's shortcuts before the page, the rest after
// it; what both leave goes to the menu bar, where Copy, Paste and Undo are Edit menu items sent to the page.
int KeyEvent(content::WebContents* contents, const input::NativeWebKeyboardEvent& event, bool unhandled) {
  OpenArcChromePage* page = PageFor(contents);
  if (!page) {
    // A page's DevTools: their keys are the page's, as in Chrome.
    if (DevToolsWindow* devtools = DevToolsWindow::AsDevToolsWindow(contents)) {
      page = PageFor(devtools->GetInspectedWebContents());
      if (!page) {
        return -1;
      }
      if (!unhandled) {
        return 0;
      }
      NSEvent* key = event.os_event.Get();
      return key && [NSApp.mainMenu performKeyEquivalent:key] ? 1 : 0;
    }
    return -1;
  }
  // Modifier-only presses arrive as flagsChanged, and each press comes as a raw key down and a char.
  if (event.GetType() != blink::WebInputEvent::Type::kRawKeyDown) {
    return 0;
  }
  // A key typed on the Mac; one a DevTools client sent has no NSEvent, and only extensions' shortcuts see it.
  NSEvent* key = event.os_event.Get();
  if (key && key.type != NSEventTypeKeyDown) {
    return 0;
  }
  id<BrowserChromePageDelegate> delegate = page.delegate;
  if (!unhandled) {
    if (key && [delegate chromePage:page handleKeyEvent:key unhandled:NO]) {
      return 1;
    }
    // An extension's keyboard shortcut (chrome.commands) before the page, as in Chrome: its accelerators wait in
    // the hidden window's registry, which only that window's focus manager would ask.
    PageHost* host = HostOf(contents);
    if (ExtensionKeybindingRegistryViews* registry =
            host ? ExtensionKeybindingRegistryViews::From(host->browser()) : nullptr) {
      ui::Accelerator accelerator = ui::GetAcceleratorFromNativeWebKeyboardEvent(event);
      if (registry->IsAcceleratorRegistered(accelerator) && registry->AcceleratorPressed(accelerator)) {
        return 1;
      }
    }
    return 0;
  }
  if (!key) {
    return 0;
  }
  if ([delegate chromePage:page handleKeyEvent:key unhandled:YES]) {
    return 1;
  }
  if ([NSApp.mainMenu performKeyEquivalent:key]) {
    return 1;
  }
  // A key nothing used goes up the page's responder chain, as from a CEF page: in a popover (an extension's
  // popup) Escape closes it.
  NSView* view = page.view;
  if ([NSStringFromClass(view.window.class) containsString:@"Popover"]) {
    [view.nextResponder keyDown:key];
    return 1;
  }
  return 0;
}

bool PageFullscreen(content::WebContents* contents, bool enter) {
  OpenArcChromePage* page = PageFor(contents);
  if (!page) {
    return false;
  }
  if (page.inPageFullscreen == enter) {
    return true;
  }
  page.inPageFullscreen = enter;
  [page.delegate webKitPage:page didChangeFullscreen:enter];
  // The page lays out at its new size once it knows its fullscreen state.
  Later(base::BindOnce(
      [](base::WeakPtr<content::WebContents> contents) {
        if (contents) {
          if (content::RenderWidgetHostView* view = contents->GetRenderWidgetHostView()) {
            view->GetRenderWidgetHost()->SynchronizeVisualProperties();
          }
        }
      },
      contents->GetWeakPtr()));
  return true;
}

int PageIsFullscreen(const content::WebContents* contents) {
  OpenArcChromePage* page = PageFor(contents);
  return page ? (page.inPageFullscreen ? 1 : 0) : -1;
}

void PageAutoResize(content::WebContents* contents, int width, int height) {
  OpenArcChromePage* page = PageFor(contents);
  id<BrowserChromePageDelegate> delegate = page.delegate;
  if ([delegate respondsToSelector:@selector(chromePage:didAutoResizeToSize:)]) {
    [delegate chromePage:page didAutoResizeToSize:NSMakeSize(width, height)];
  }
}

bool IsPage(const content::WebContents* contents) {
  return PageFor(contents) != nil;
}

bool ActionWindowActive(content::WebContents* contents) {
  OpenArcChromePage* page = PageFor(contents);
  NSWindow* window = page.view.window;
  return page && !page.isExtensionPage && NSApp.isActive && window.isKeyWindow && window.isVisible &&
         !window.isMiniaturized && !page.view.isHiddenOrHasHiddenAncestor &&
         contents->GetVisibility() == content::Visibility::VISIBLE;
}

void ShowActionPopup(content::WebContents* contents, const GURL& url, base::OnceCallback<void(bool)> callback) {
  OpenArcChromePage* page = PageFor(contents);
  id<BrowserChromePageDelegate> delegate = page.delegate;
  if (![delegate respondsToSelector:@selector(chromePage:showActionPopup:completion:)]) {
    std::move(callback).Run(false);
    return;
  }
  auto reply = std::make_shared<base::OnceCallback<void(bool)>>(std::move(callback));
  [delegate chromePage:page showActionPopup:NS(url.spec()) completion:^(BOOL shown) {
    if (*reply) {
      std::move(*reply).Run(shown);
    }
  }];
}

// window.focus() from another page, a notification click: the app shows the page's tab.
bool PageActivate(content::WebContents* contents) {
  OpenArcChromePage* page = PageFor(contents);
  if (!page) {
    return false;
  }
  id<BrowserChromePageDelegate> delegate = page.delegate;
  if ([delegate respondsToSelector:@selector(chromePageRequestsActivation:)]) {
    [delegate chromePageRequestsActivation:page];
  }
  return true;
}

// Another page wrote into the page's first document while its address was loading: Chrome shows about:blank
// from then on, and so does the tab, not the address that never loaded.
void PageNavigationState(content::WebContents* contents, unsigned flags) {
  if (flags & content::INVALIDATE_TYPE_URL) {
    [PageFor(contents) pageAddressChangedShowingBlank];
  }
}

// A link the page opens elsewhere: the app may show it in Peek or a small window, as CEF's tabs do.
bool PageOpenURL(content::WebContents* source, const GURL& url, WindowOpenDisposition disposition, bool user_gesture) {
  OpenArcChromePage* page = PageFor(source);
  id<BrowserChromePageDelegate> delegate = page.delegate;
  if (!page || !url.is_valid() ||
      ![delegate respondsToSelector:@selector(chromePage:openURLString:disposition:userGesture:)]) {
    return false;
  }
  return [delegate chromePage:page
                openURLString:NS(url.spec())
                  disposition:static_cast<NSInteger>(disposition)
                  userGesture:user_gesture];
}

void PageBeforeUnload(content::WebContents* contents, bool proceed) {
  if (!proceed) {
    [PageFor(contents) pageCloseCanceled];
  }
}

// A page's getDisplayMedia(): OpenArc's screen share picker over the page, as on CEF; the page gets the source
// picked there (display_share.cc), and Chrome's capture indicator follows the stream.
bool DisplayMediaRequest(content::WebContents* contents,
                         const content::MediaStreamRequest& request,
                         content::MediaResponseCallback& callback) {
  OpenArcChromePage* page = PageFor(contents);
  id<BrowserChromePageDelegate> delegate = page.delegate;
  // Chrome resolves a source change itself. Only the initial request needs a picker.
  if (!page || !request.requested_video_device_ids.empty() ||
      request.video_type != blink::mojom::MediaStreamType::DISPLAY_VIDEO_CAPTURE ||
      ![delegate respondsToSelector:@selector(chromePage:requestScreenShareForOrigin:completion:)]) {
    return false;
  }
  auto pending = std::make_shared<content::MediaResponseCallback>(std::move(callback));
  auto copied = std::make_shared<content::MediaStreamRequest>(request);
  base::WeakPtr<content::WebContents> weak_contents = contents->GetWeakPtr();
  [delegate chromePage:page
      requestScreenShareForOrigin:NS(request.security_origin.spec())
                       completion:^(NSString* mediaID) {
                         if (!*pending) {
                           return;
                         }
                         openarc::AnswerDisplayMedia(weak_contents.get(), *copied, UTF8(mediaID),
                                                     std::move(*pending));
                       }];
  return true;
}

void ReportCapture(content::WebContents* contents) {
  OpenArcChromePage* page = PageFor(contents);
  if (page) {
    auto indicator = MediaCaptureDevicesDispatcher::GetInstance()->GetMediaStreamCaptureIndicator();
    [page.delegate webKitPage:page
        didChangeCaptureVideo:(openarc::IsSharingDisplay(contents) || indicator->IsCapturingVideo(contents))
                        audio:indicator->IsCapturingAudio(contents)];
  }
}

// A page started, moved or stopped sharing a tab: its delegate hears which page it shares now.
void ReportTabShare(content::WebContents* capturer, content::WebContents* shared) {
  ReportCapture(capturer);
  OpenArcChromePage* page = PageFor(capturer);
  id<BrowserChromePageDelegate> delegate = page.delegate;
  if ([delegate respondsToSelector:@selector(chromePage:didShareTab:)]) {
    [delegate chromePage:page didShareTab:shared ? PageFor(shared) : nil];
  }
}

bool TargetURL(content::WebContents* contents, const GURL& url) {
  OpenArcChromePage* page = PageFor(contents);
  if (!page) {
    return false;
  }
  [page.delegate chromePage:page didChangeStatus:url.is_valid() ? NS(url.spec()) : @""];
  return true;
}

// A sign-in Chrome's password manager would ask to save: OpenArc asks and keeps it in its Keychain store, as on
// CEF, so Chrome neither shows its prompt nor saves (patches/password-prompts.patch).
bool PasswordSubmitted(content::WebContents* contents,
                       const GURL& url,
                       const std::u16string& username,
                       const std::u16string& password) {
  OpenArcChromePage* page = PageFor(contents);
  id<BrowserChromePageDelegate> delegate = page.delegate;
  if (!page || ![delegate respondsToSelector:@selector(chromePage:didSubmitPasswordWithURLString:username:password:)]) {
    return false;
  }
  [delegate chromePage:page
      didSubmitPasswordWithURLString:NS(url.spec())
                            username:base::SysUTF16ToNSString(username)
                            password:base::SysUTF16ToNSString(password)];
  return true;
}

// The frame a password form was announced from, as the app names it: the frame's process and routing ids.
NSString* FrameID(content::RenderFrameHost* frame) {
  content::GlobalRenderFrameHostId id = frame->GetGlobalId();
  return [NSString stringWithFormat:@"%d:%d", id.child_id.value(), id.frame_routing_id];
}

content::RenderFrameHost* FrameWithID(NSString* frameID) {
  NSArray<NSString*>* parts = [frameID componentsSeparatedByString:@":"];
  if (parts.count != 2) {
    return nullptr;
  }
  return content::RenderFrameHost::FromID(parts[0].intValue, parts[1].intValue);
}

// A frame of one of OpenArc's pages has a password form: the app offers its saved sign-ins once per document.
void PasswordFormFound(content::RenderFrameHost* frame) {
  content::WebContents* contents = content::WebContents::FromRenderFrameHost(frame);
  OpenArcChromePage* page = contents ? PageFor(contents) : nil;
  id<BrowserChromePageDelegate> delegate = page.delegate;
  if (!page || ![delegate respondsToSelector:@selector(chromePage:didFindPasswordFormInFrame:urlString:)]) {
    return;
  }
  // Chrome parses a document's forms again as they change; the frame token and address name the document.
  static auto* announced = new std::set<std::string>();
  const std::string key = frame->GetFrameToken().ToString() + " " + frame->GetLastCommittedURL().spec();
  if (!announced->insert(key).second) {
    return;
  }
  if (announced->size() > 1000) {
    announced->clear();
    announced->insert(key);
  }
  [delegate chromePage:page
      didFindPasswordFormInFrame:FrameID(frame)
                       urlString:NS(frame->GetLastCommittedURL().spec())];
}

// Fills the first password field of the frame's document and the username field before it, as CEF's renderer
// does (Sources/Helper/RendererProcessApp.cc). Runs in an isolated world, so the page's scripts never see the
// call; the page sees input and change events as from typing.
constexpr char kPasswordFillScript[] = R"JS(
(function (username, password) {
  'use strict';
  const Input = HTMLInputElement;
  const setValue = Object.getOwnPropertyDescriptor(Input.prototype, 'value').set;
  const textTypes = new Set(['text', 'email', 'tel', '']);
  function usernameField(field) {
    const root = field.form || document;
    const inputs = Array.from(root.querySelectorAll('input'));
    const named = inputs.find((i) => /username|email/.test(i.autocomplete || '') && textTypes.has(i.type));
    if (named) return named;
    for (let i = inputs.indexOf(field) - 1; i >= 0; i--) {
      if (textTypes.has(inputs[i].type)) return inputs[i];
    }
    return null;
  }
  function put(field, value) {
    setValue.call(field, value);
    field.dispatchEvent(new Event('input', { bubbles: true }));
    field.dispatchEvent(new Event('change', { bubbles: true }));
  }
  const field = document.querySelector('input[type="password"]');
  if (!field) return;
  const user = usernameField(field);
  if (user && username) put(user, username);
  put(field, password);
})
)JS";

// A download may outlive its page or start after the page closed. Its manager still knows the profile.
class DownloadsWatch : public content::DownloadManager::Observer, public download::DownloadItem::Observer {
 public:
  void Watch(Profile* profile) {
    content::DownloadManager* manager = profile->GetDownloadManager();
    if (!manager || managers_.count(manager)) {
      return;
    }
    managers_.emplace(manager, profile->GetWeakPtr());
    manager->AddObserver(this);
    ApplyDirectory(manager, profile);
  }

  // Older hosts supply a single folder.
  void SetDirectory(const base::FilePath& directory) {
    directory_ = directory;
    RefreshDirectories();
  }

  void SetDirectoryResolver(NSString* (^resolver)(NSString*)) {
    directory_resolver_ = [resolver copy];
    RefreshDirectories();
  }

  void Cancel(uint32_t identifier) { active_.Cancel(identifier); }
  void Accept(uint32_t identifier) { active_.Accept(identifier); }

  // content::DownloadManager::Observer:
  void OnDownloadCreated(content::DownloadManager* manager, download::DownloadItem* item) override {
    // Chrome makes an item for every download in the profile's history as it starts; only new ones are news.
    if (item->GetState() != download::DownloadItem::IN_PROGRESS) {
      return;
    }
    auto owner = managers_.find(manager);
    if (owner == managers_.end()) {
      return;
    }
    Owner source{owner->second, nil};
    if (Profile* profile = source.profile.get(); profile && profile->IsOffTheRecord()) {
      OpenArcChromePage* page = PageFor(content::DownloadItemUtils::GetWebContents(item));
      id<BrowserChromePageDelegate> delegate = page.delegate;
      if ([page contents] && [page contents]->GetBrowserContext() == profile &&
          [delegate respondsToSelector:@selector(privateDownloadHandler)]) {
        source.handler = delegate.privateDownloadHandler;
      }
    }
    if (active_.Track(item, std::move(source), this)) {
      Report(item);
    }
  }
  void ManagerGoingDown(content::DownloadManager* manager) override {
    manager->RemoveObserver(this);
    managers_.erase(manager);
  }

  // download::DownloadItem::Observer:
  void OnDownloadUpdated(download::DownloadItem* item) override {
    Report(item);
  }
  void OnDownloadDestroyed(download::DownloadItem* item) override {
    active_.Forget(item, this);
  }

 private:
  void Report(download::DownloadItem* item) {
    const auto transfer = active_.Snapshot(item, this);
    if (!transfer) {
      return;
    }
    Profile* profile = transfer->owner.profile.get();
    auto* context = content::DownloadItemUtils::GetBrowserContext(item);
    if (!profile || (context && context != profile)) {
      return;
    }
    OpenArcChromePage* page = PageFor(content::DownloadItemUtils::GetWebContents(item));
    if (page && (![page contents] || [page contents]->GetBrowserContext() != profile)) {
      return;
    }
    // The app's BrowserDownloadState raw values, as the CEF bridge reports them.
    NSString* state = @"inProgress";
    switch (item->GetState()) {
      case download::DownloadItem::COMPLETE:
        state = @"completed";
        break;
      case download::DownloadItem::CANCELLED:
        state = @"canceled";
        break;
      case download::DownloadItem::INTERRUPTED:
        state = @"interrupted";
        break;
      default:
        break;
    }
    NSMutableDictionary<NSString*, id>* info = [@{
      @"id" : [NSString stringWithFormat:@"chrome-%u", transfer->identifier],
      @"fileName" : NS(item->GetFileNameToReportUser().value()),
      @"url" : NS(item->GetURL().spec()),
      @"fullPath" : NS(item->GetTargetFilePath().value()),
      @"receivedBytes" : @(item->GetReceivedBytes()),
      @"totalBytes" : @(item->GetTotalBytes()),
      @"currentSpeed" : @(item->CurrentSpeed()),
      @"state" : state,
    } mutableCopy];
    if (item->GetState() == download::DownloadItem::IN_PROGRESS) {
      if (item->IsInsecure()) {
        info[@"insecure"] = @YES;
      }
      if (item->IsDangerous()) {
        info[@"harmful"] = @YES;
      }
    }
    if (profile->IsRegularProfile() && !profile->IsOffTheRecord() && !profile->GetPath().empty()) {
      info[@"profilePath"] = NS(profile->GetPath().value());
    }
    if (page.delegate) {
      [page reportDownload:info];
    } else if (BrowserPrivateDownloadHandler handler = transfer->owner.handler) {
      handler(info);
    } else if (info[@"profilePath"]) {
      // No substitute page: it could close an unrelated tab or change the transfer's owner.
      [NSNotificationCenter.defaultCenter postNotificationName:@"OpenArcChromeProfileDownload"
                                                       object:info[@"profilePath"]
                                                     userInfo:info];
    }
  }

  void RefreshDirectories() {
    for (const auto& [manager, profile] : managers_) {
      if (profile) {
        ApplyDirectory(manager, profile.get());
      }
    }
  }

  void ApplyDirectory(content::DownloadManager* manager, Profile* profile) {
    base::FilePath directory = directory_;
    if (directory_resolver_) {
      const auto& path = profile->GetOriginalProfile()->GetPath();
      if (path.empty()) {
        return;
      }
      directory = base::FilePath(base::SysNSStringToUTF8(directory_resolver_(NS(path.BaseName().value()))));
      if (!directory.IsAbsolute()) {
        return;
      }
    }
    DownloadPrefs* prefs = directory.empty() ? nullptr : DownloadPrefs::FromDownloadManager(manager);
    if (!prefs) {
      return;
    }
    if (prefs->DownloadPath() != directory) {
      prefs->SetDownloadPath(directory);
    }
    if (prefs->SaveFilePath() != directory) {
      prefs->SetSaveFilePath(directory);
    }
  }

  std::map<raw_ptr<content::DownloadManager>, base::WeakPtr<Profile>> managers_;
  struct Owner {
    base::WeakPtr<Profile> profile;
    BrowserPrivateDownloadHandler handler;
  };
  openarc::ActiveDownloads<raw_ptr<download::DownloadItem>, Owner> active_;
  base::FilePath directory_;
  NSString* (^directory_resolver_)(NSString*) = nil;
};

// Camera and microphone use of OpenArc's pages, for the tab's capture indicator, as CEF reports it.
class CaptureWatch : public MediaStreamCaptureIndicator::Observer {
 public:
  static void Start() {
    static CaptureWatch* watch = nullptr;
    if (watch) {
      return;
    }
    watch = new CaptureWatch();
    watch->indicator_ = MediaCaptureDevicesDispatcher::GetInstance()->GetMediaStreamCaptureIndicator();
    watch->indicator_->AddObserver(watch);
  }

  void OnIsCapturingVideoChanged(content::WebContents* contents, bool capturing) override { ReportCapture(contents); }
  void OnIsCapturingAudioChanged(content::WebContents* contents, bool capturing) override { ReportCapture(contents); }

 private:
  scoped_refptr<MediaStreamCaptureIndicator> indicator_;
};

// The site settings' names for Chrome's content settings (BrowserTabController.mm, SiteSettingTypes).
std::optional<ContentSettingsType> ContentSettingsTypeOfKind(NSString* kind) {
  static NSDictionary<NSString*, NSNumber*>* kinds = @{
    @"location" : @(static_cast<int>(ContentSettingsType::GEOLOCATION)),
    @"notifications" : @(static_cast<int>(ContentSettingsType::NOTIFICATIONS)),
    @"clipboard" : @(static_cast<int>(ContentSettingsType::CLIPBOARD_READ_WRITE)),
    @"popups" : @(static_cast<int>(ContentSettingsType::POPUPS)),
    @"sound" : @(static_cast<int>(ContentSettingsType::SOUND)),
    @"automaticDownloads" : @(static_cast<int>(ContentSettingsType::AUTOMATIC_DOWNLOADS)),
    @"midi" : @(static_cast<int>(ContentSettingsType::MIDI_SYSEX)),
    @"windowManagement" : @(static_cast<int>(ContentSettingsType::WINDOW_MANAGEMENT)),
    @"localFonts" : @(static_cast<int>(ContentSettingsType::LOCAL_FONTS)),
    @"idleDetection" : @(static_cast<int>(ContentSettingsType::IDLE_DETECTION)),
    @"autoPictureInPicture" : @(static_cast<int>(ContentSettingsType::AUTO_PICTURE_IN_PICTURE)),
  };
  NSNumber* type = kinds[kind];
  if (!type) {
    return std::nullopt;
  }
  return static_cast<ContentSettingsType>(type.intValue);
}

DownloadsWatch& Downloads() {
  static auto* watch = new DownloadsWatch();
  return *watch;
}

NSData* PNGData(const SkBitmap& bitmap) {
  std::optional<std::vector<uint8_t>> png = gfx::PNGCodec::EncodeBGRASkBitmap(bitmap, /*discard_transparency=*/false);
  return png ? [NSData dataWithBytes:png->data() length:png->size()] : nil;
}

NSString* TextOfValue(const base::Value& value) {
  if (value.is_none()) {
    return nil;
  }
  if (value.is_string()) {
    return NS(value.GetString());
  }
  if (value.is_bool()) {
    return value.GetBool() ? @"true" : @"false";
  }
  if (value.is_int()) {
    return [NSString stringWithFormat:@"%d", value.GetInt()];
  }
  if (value.is_double()) {
    return [NSString stringWithFormat:@"%g", value.GetDouble()];
  }
  return nil;
}

}  // namespace

namespace openarc {

NSArray* WithoutHostWindows(NSArray* elements) {
  if (!g_host_windows.count) {
    return elements;
  }
  NSMutableArray* shown = [NSMutableArray array];
  for (id element in elements) {
    if (![g_host_windows containsObject:element]) {
      [shown addObject:element];
      continue;
    }
    // A dialog of Chrome's is a sheet of its hidden window (an extension asks for a permission) and in sight all the
    // same: it takes that window's place, or VoiceOver would not find it.
    for (NSWindow* sheet in static_cast<NSWindow*>(element).sheets) {
      if (sheet.visible && ![elements containsObject:sheet]) {
        [shown addObject:sheet];
      }
    }
  }
  return shown;
}

// OpenArc's throttles: its tabs open only the chrome:// pages that work in a tab.
// Addresses the app takes from a page before Chrome loads them, in any frame, as CEF's tabs take them in
// OnBeforeBrowse: a web sign-in's callback, an app's link, a shared page's Add to OpenArc button.
class HandOverThrottle : public content::NavigationThrottle {
 public:
  using content::NavigationThrottle::NavigationThrottle;

  ThrottleCheckResult WillStartRequest() override {
    ThrottleCheckResult result = Check();
    if (result.action() != PROCEED) {
      return result;
    }
    return PeeksLink() || MovesToWebKit() ? CANCEL : PROCEED;
  }
  ThrottleCheckResult WillRedirectRequest() override {
    ThrottleCheckResult result = Check();
    return result.action() == PROCEED && MovesToWebKit() ? CANCEL : result;
  }
  const char* GetNameForLogging() override { return "OpenArcHandOverThrottle"; }

 private:
  // The page leaves for a site that plays its video in WebKit, which the app moves the tab to. Back and Forward
  // stay, as CEF's tabs decide in OnBeforeBrowse.
  bool MovesToWebKit() {
    content::NavigationHandle* handle = navigation_handle();
    if (!handle->IsInPrimaryMainFrame() || handle->IsPost() ||
        (handle->GetPageTransition() & ui::PAGE_TRANSITION_FORWARD_BACK)) {
      return false;
    }
    OpenArcChromePage* page = PageFor(handle->GetWebContents());
    id<BrowserChromePageDelegate> delegate = page.delegate;
    return page && [delegate respondsToSelector:@selector(chromePage:movesToWebKitURLString:)] &&
           [delegate chromePage:page movesToWebKitURLString:NS(handle->GetURL().spec())];
  }

  // A link clicked in the page, not typed, restored, scripted or a form post, which the app shows in Peek instead
  // (its setting for links from pinned tabs), as CEF's tabs decide in OnBeforeBrowse.
  bool PeeksLink() {
    content::NavigationHandle* handle = navigation_handle();
    const ui::PageTransition transition = handle->GetPageTransition();
    if (!handle->IsInPrimaryMainFrame() || !handle->HasUserGesture() || handle->IsPost() ||
        !ui::PageTransitionCoreTypeIs(transition, ui::PAGE_TRANSITION_LINK) ||
        (transition & (ui::PAGE_TRANSITION_FORWARD_BACK | ui::PAGE_TRANSITION_FROM_ADDRESS_BAR |
                       ui::PAGE_TRANSITION_CLIENT_REDIRECT))) {
      return false;
    }
    OpenArcChromePage* page = PageFor(handle->GetWebContents());
    id<BrowserChromePageDelegate> delegate = page.delegate;
    return page && [delegate respondsToSelector:@selector(chromePage:peeksLinkToURLString:)] &&
           [delegate chromePage:page peeksLinkToURLString:NS(handle->GetURL().spec())];
  }

  ThrottleCheckResult Check() {
    content::NavigationHandle* handle = navigation_handle();
    if (BlockSubframeShare(*handle)) {
      return CANCEL;
    }
    OpenArcChromePage* page = PageFor(handle->GetWebContents());
    id<BrowserChromePageDelegate> delegate = page.delegate;
    if (!page || ![delegate respondsToSelector:@selector(chromePage:handsOverURLString:mainFrame:)]) {
      return PROCEED;
    }
    return [delegate chromePage:page
             handsOverURLString:NS(handle->GetURL().spec())
                      mainFrame:handle->IsInPrimaryMainFrame()]
               ? CANCEL
               : PROCEED;
  }
};

void NavigationThrottles(content::NavigationThrottleRegistry& registry) {
  content::NavigationHandle& handle = registry.GetNavigationHandle();
  if (!PageFor(handle.GetWebContents())) {
    return;
  }
  registry.AddThrottle(std::make_unique<HandOverThrottle>(registry));
  if (handle.IsInPrimaryMainFrame()) {
    registry.AddThrottle(CreateTabPageThrottle(registry));
  }
}

// A permission prompt for one of OpenArc's pages shows in OpenArc's window, as on CEF.
std::unique_ptr<permissions::PermissionPrompt> PagePermissionPrompt(content::WebContents* contents,
                                                                    permissions::PermissionPrompt::Delegate* delegate) {
  OpenArcChromePage* page = PageFor(contents);
  if (!page) {
    return nullptr;
  }
  return CreatePermissionPrompt(page, page.delegate, delegate);
}

// Developer Tools of OpenArc's pages (patches/devtools-undocked.patch): they open in Chrome's window of their own,
// which the app docks beside the page before it shows. Docked, they show their frontend's close button, as Chrome's
// docked tools do; the frontend, which never docks itself, hides it otherwise.
bool DevToolsDocked(content::WebContents* inspected) {
  OpenArcChromePage* page = PageFor(inspected);
  id<BrowserChromePageDelegate> delegate = page.delegate;
  return page && [delegate respondsToSelector:@selector(chromePageDevToolsDockSide:)] &&
         [delegate chromePageDevToolsDockSide:page] != 3;
}

// The frontend's dock controller puts its close button in the main toolbar once its UI is up, which can be after
// the load Chrome reports: the script waits for the root view (the controller can't be made before the frontend's
// strings are), up to 10 s. A script run this way has no address of its own, so the module's is the page's.
void ShowDevToolsCloseButton(content::WebContents* frontend, bool shown) {
  const std::u16string script = base::UTF8ToUTF16(
      std::string("import(new URL('ui/legacy/legacy.js', location.href).href).then(async (legacy) => {"
                  "  for (let attempt = 0; attempt < 200; attempt++) {"
                  "    if (document.querySelector('.root-view')) {"
                  "      try {"
                  "        const button = legacy.DockController.DockController.instance().closeButton;"
                  "        if (button.element.isConnected) { button.setVisible(") +
      (shown ? "true" : "false") +
      "); return; }"
      "      } catch {}"
      "    }"
      "    await new Promise((resolve) => setTimeout(resolve, 50));"
      "  }"
      "})");
  frontend->GetPrimaryMainFrame()->ExecuteJavaScript(script, base::NullCallback());
}

void DevToolsWillShow(content::WebContents* inspected, BrowserWindowInterface* devtools) {
  OpenArcChromePage* page = PageFor(inspected);
  id<BrowserChromePageDelegate> delegate = page.delegate;
  if (!page || !devtools || ![delegate respondsToSelector:@selector(chromePage:willShowDevToolsWindow:)]) {
    return;
  }
  if (NSWindow* window = devtools->GetWindow()->GetNativeWindow().GetNativeNSWindow()) {
    [delegate chromePage:page willShowDevToolsWindow:window];
  }
}

void DevToolsLoaded(content::WebContents* inspected, content::WebContents* frontend) {
  if (frontend && DevToolsDocked(inspected)) {
    ShowDevToolsCloseButton(frontend, true);
  }
}

void SetDevToolsDockSide(NSInteger side) {
  GlobalBrowserCollection::GetInstance()->ForEach([side](BrowserWindowInterface* browser) {
    DevToolsWindow* tools = browser->GetType() == BrowserWindowInterface::Type::TYPE_DEVTOOLS
                                ? DevToolsWindow::AsDevToolsWindow(browser)
                                : nullptr;
    content::WebContents* frontend = tools ? browser->GetTabStripModel()->GetActiveWebContents() : nullptr;
    if (frontend && PageFor(tools->GetInspectedWebContents())) {
      ShowDevToolsCloseButton(frontend, side != 3);
    }
    return true;
  });
}

namespace {

// openarc_engine_hooks.h's g_other_passkeys. The scripts that hand requests to the app run in main frames only.
bool OtherPasskeys(content::RenderFrameHost& frame, bool chosen) {
  content::WebContents* contents = content::WebContents::FromRenderFrameHost(&frame);
  OpenArcChromePage* page = contents ? PageFor(contents) : nil;
  if (!page.offersOtherPasskeys || frame.GetParentOrOuterDocument()) {
    return false;
  }
  if (chosen) {
    page.offersOtherPasskeys = NO;
    id<BrowserChromePageDelegate> delegate = page.delegate;
    if ([delegate respondsToSelector:@selector(chromePageDidChooseOtherPasskeys:)]) {
      [delegate chromePageDidChooseOtherPasskeys:page];
    }
  }
  return true;
}

}  // namespace

void StartPages() {
  g_devtools_will_show = &DevToolsWillShow;
  g_devtools_loaded = &DevToolsLoaded;
  g_key_event = &KeyEvent;
  g_page_fullscreen = &PageFullscreen;
  g_page_is_fullscreen = &PageIsFullscreen;
  g_target_url = &TargetURL;
  g_is_page = &IsPage;
  g_action_window_active = &ActionWindowActive;
  g_action_popup = &ShowActionPopup;
  g_extension_panel = [](content::WebContents* contents, const GURL& url, bool open, bool contextual) -> bool {
    OpenArcChromePage* page = PageFor(contents);
    id<BrowserChromePageDelegate> delegate = page.delegate;
    return [delegate respondsToSelector:@selector(chromePage:extensionPanel:open:contextual:)] &&
           [delegate chromePage:page extensionPanel:NS(url.spec()) open:open contextual:contextual];
  };
  g_page_activate = &PageActivate;
  g_page_navigation_state = &PageNavigationState;
  g_page_before_unload = &PageBeforeUnload;
  g_page_open_url = &PageOpenURL;
  g_hidden_from_extensions = &HiddenFromExtensions;
  g_downloads_ui_off = true;
  g_display_media_request = &DisplayMediaRequest;
  openarc::SetTabShareObserver(base::BindRepeating(&ReportTabShare));
  g_page_auto_resize = &PageAutoResize;
  g_other_passkeys = &OtherPasskeys;
  g_navigation_throttles = &NavigationThrottles;
  g_permission_prompt = &PagePermissionPrompt;
  g_password_submitted = &PasswordSubmitted;
  g_password_form_found = &PasswordFormFound;
  g_form_history_off = true;
  g_addresses_and_cards_off = true;
  StartContextMenus();
}

void StopPages() {
  g_quitting = true;
}

OpenArcChromePage* PageForContents(const content::WebContents* contents) {
  return PageFor(contents);
}

content::WebContents* LastPageContents(content::BrowserContext* context) {
  auto last = LastPages().find(context);
  OpenArcChromePage* page = last == LastPages().end() ? nil : last->second;
  return page ? page.contents : nullptr;
}

NSInteger ImportCookies(NSArray<NSDictionary<NSString*, id>*>* cookies, NSString* profilePath, BOOL ephemeral) {
  if (g_quitting || !g_browser_process || !g_browser_process->profile_manager()) {
    return 0;
  }
  ProfileManager* profiles = g_browser_process->profile_manager();
  const base::FilePath dir = ProfileDir(profilePath);
  Profile* profile = profiles->GetProfileByPath(dir);
  if (!profile) {
    profile = profiles->GetProfile(dir);
  }
  if (profile && ephemeral) {
    profile = profile->GetPrimaryOTRProfile(/*create_if_needed=*/false);
  }
  network::mojom::CookieManager* manager =
      profile ? profile->GetDefaultStoragePartition()->GetCookieManagerForBrowserProcess() : nullptr;
  if (!manager) {
    return 0;
  }
  NSInteger count = 0;
  for (NSDictionary<NSString*, id>* item in cookies) {
    const GURL url(UTF8(item[@"url"]));
    if (!url.is_valid()) {
      continue;
    }
    net::CookieSameSite same_site = net::CookieSameSite::UNSPECIFIED;
    switch ([item[@"sameSite"] integerValue]) {
      case 0:
        same_site = net::CookieSameSite::NO_RESTRICTION;
        break;
      case 1:
        same_site = net::CookieSameSite::LAX_MODE;
        break;
      case 2:
        same_site = net::CookieSameSite::STRICT_MODE;
        break;
      default:
        break;
    }
    const bool http_only = [item[@"httpOnly"] boolValue];
    // `expires` counts microseconds since 1601, as CEF's cookie times do. An empty domain is a host-only cookie.
    std::unique_ptr<net::CanonicalCookie> cookie = net::CanonicalCookie::CreateSanitizedCookie(
        url, UTF8(item[@"name"]), UTF8(item[@"value"]), UTF8(item[@"domain"]), UTF8(item[@"path"]),
        /*creation_time=*/base::Time(),
        base::Time::FromDeltaSinceWindowsEpoch(base::Microseconds([item[@"expires"] longLongValue])),
        /*last_access_time=*/base::Time(), [item[@"secure"] boolValue], http_only, same_site,
        net::COOKIE_PRIORITY_DEFAULT, /*partition_key=*/std::nullopt, /*status=*/nullptr);
    if (!cookie) {
      continue;
    }
    net::CookieOptions options;
    if (http_only) {
      options.set_include_httponly();
    }
    options.set_same_site_cookie_context(net::CookieOptions::SameSiteCookieContext::MakeInclusive());
    manager->SetCanonicalCookie(*cookie, url, options, base::DoNothing());
    count += 1;
  }
  return count;
}

void CopyCookies(NSString* profilePath, BOOL ephemeral, void (^completion)(NSArray<NSDictionary<NSString*, id>*>*)) {
  void (^done)(NSArray<NSDictionary<NSString*, id>*>*) = [completion copy];
  Profile* profile = g_quitting || !g_browser_process || !g_browser_process->profile_manager()
                         ? nullptr
                         : g_browser_process->profile_manager()->GetProfileByPath(ProfileDir(profilePath));
  if (profile && ephemeral) {
    profile = profile->GetPrimaryOTRProfile(/*create_if_needed=*/false);
  }
  network::mojom::CookieManager* manager =
      profile ? profile->GetDefaultStoragePartition()->GetCookieManagerForBrowserProcess() : nullptr;
  if (!manager) {
    dispatch_async(dispatch_get_main_queue(), ^{
      done(@[]);
    });
    return;
  }
  manager->GetAllCookies(base::BindOnce(^(const net::CookieList& list) {
    NSMutableArray<NSDictionary<NSString*, id>*>* cookies = [NSMutableArray arrayWithCapacity:list.size()];
    for (const net::CanonicalCookie& cookie : list) {
      // As CEF's cookie visitor reports them: times in microseconds since 1601, SameSite as cef_cookie_same_site_t
      // (unspecified 0, none 1, lax 2, strict 3).
      [cookies addObject:@{
        @"name" : NS(cookie.Name()),
        @"value" : NS(cookie.Value()),
        @"domain" : NS(cookie.Domain()),
        @"path" : NS(cookie.Path()),
        @"secure" : @(cookie.SecureAttribute()),
        @"httpOnly" : @(cookie.IsHttpOnly()),
        @"hasExpires" : @(cookie.IsPersistent()),
        @"expires" : @(cookie.ExpiryDate().ToDeltaSinceWindowsEpoch().InMicroseconds()),
        @"sameSite" : @(static_cast<int>(cookie.SameSite()) + 1),
      }];
    }
    done(cookies);
  }));
}

void PageBridgeMessage(content::RenderFrameHost* frame, const std::string& channel, const std::string& json,
                       NSData* data) {
  content::WebContents* contents = frame ? content::WebContents::FromRenderFrameHost(frame) : nullptr;
  OpenArcChromePage* page = contents ? PageFor(contents) : nil;
  id<BrowserChromePageDelegate> delegate = page.delegate;
  SEL selector = @selector(chromePage:didReceiveBridgeMessage:channel:data:frameID:frameURLString:mainFrame:);
  if (!page || ![delegate respondsToSelector:selector]) {
    return;
  }
  // The frame's own address, never the page's word, says whose message this is.
  [delegate chromePage:page
      didReceiveBridgeMessage:NS(json)
                      channel:NS(channel)
                         data:data
                      frameID:FrameID(frame)
               frameURLString:NS(frame->GetLastCommittedURL().spec())
                    mainFrame:frame->GetParentOrOuterDocument() == nullptr];
}

void SetDownloadDirectory(NSString* path) {
  Downloads().SetDirectory(path.length ? base::FilePath(base::SysNSStringToUTF8(path)) : base::FilePath());
}

void SetDownloadDirectoryResolver(NSString* (^resolver)(NSString*)) {
  Downloads().SetDirectoryResolver(resolver);
}

// The number in "chrome-<number>", 0 for another engine's download.
static uint32_t DownloadNumber(NSString* downloadID) {
  NSString* prefix = @"chrome-";
  return [downloadID hasPrefix:prefix]
             ? static_cast<uint32_t>([downloadID substringFromIndex:prefix.length].longLongValue)
             : 0;
}

void CancelDownload(NSString* downloadID) {
  Downloads().Cancel(DownloadNumber(downloadID));
}

void AcceptInsecureDownload(NSString* downloadID) {
  Downloads().Accept(DownloadNumber(downloadID));
}

}  // namespace openarc

#pragma mark - OpenArcChromePage

@implementation OpenArcChromePage {
  NSView* _container;
  raw_ptr<content::WebContents> _contents;
  std::unique_ptr<PageObserver> _observer;
  std::unique_ptr<openarc::PageSession> _session;
  NSString* _profilePath;
  BOOL _ephemeral;
  NSString* _pendingURL;
  // The address the page starts on (about:blank for a tab's page), until the app loads its own.
  NSString* _startURL;
  NSString* _currentURL;
  NSString* _title;
  // The page shows something: the app loaded an address in it, or Chrome made it for a page that opened it.
  BOOL _hasPage;
  BOOL _isLoading;
  BOOL _canGoBack;
  BOOL _canGoForward;
  BOOL _audioMuted;
  BOOL _closed;
  BOOL _pendingFocus;
  // The page's tab is closing through closeRunningUnloadHandlers, waiting on its beforeunload.
  BOOL _closeRequested;
  // The page sizes itself to its content between these (an extension's popup); zero when it doesn't.
  NSSize _autoResizeMin;
  NSSize _autoResizeMax;
  BOOL _reportedAudible;
  BOOL _reportedPlaying;
  BOOL _reportedPaused;
  BOOL _reportedVideo;
  double _mediaVolume;
}

@synthesize delegate = _delegate;
@synthesize inPageFullscreen = _inPageFullscreen;
@synthesize offersOtherPasskeys = _offersOtherPasskeys;

- (instancetype)initWithURLString:(NSString*)urlString
                      profilePath:(NSString*)profilePath
                        ephemeral:(BOOL)ephemeral
                         delegate:(id<BrowserChromePageDelegate>)delegate {
  self = [super init];
  if (!self) {
    return nil;
  }
  _delegate = delegate;
  _profilePath = [profilePath copy];
  _ephemeral = ephemeral;
  _container = [[NSView alloc] initWithFrame:NSMakeRect(0, 0, 800, 600)];
  _container.wantsLayer = YES;
  _container.autoresizesSubviews = YES;
  _currentURL = urlString ?: @"";
  _title = @"";
  _mediaVolume = 1;
  if (urlString.length == 0) {
    return self;  // Contents arrive through -adoptContents: (a page's popup).
  }
  _pendingURL = [urlString copy];
  _startURL = _pendingURL;
  if (g_quitting || !g_browser_process || !g_browser_process->profile_manager()) {
    return self;
  }
  ProfileManager* profiles = g_browser_process->profile_manager();
  base::FilePath dir = ProfileDir(_profilePath);
  if (Profile* profile = profiles->GetProfileByPath(dir)) {
    [self createPageInProfile:profile];
  } else {
    OpenArcChromePage* __weak weakSelf = self;
    // Profile prefs ask whether iCloud Keychain holds passkeys; answer from the
    // last result instead of a synchronous XPC per profile.
    ScopedICloudKeychainAnswerForPrefDefaults cached_icloud_keychain_answer;
    profiles->CreateProfileAsync(dir, base::BindOnce(^(Profile* loaded) {
                                   if (loaded) {
                                     [weakSelf createPageInProfile:loaded];
                                   }
                                 }));
  }
  return self;
}

- (void)dealloc {
  [self close];
}

- (void)createPageInProfile:(Profile*)profile {
  if (_closed || g_quitting) {
    return;
  }
  if (_ephemeral) {
    profile = profile->GetPrimaryOTRProfile(/*create_if_needed=*/true);
  }
  PageHost* host = HostFor(profile);
  if (!host) {
    return;
  }
  // The page starts hidden and counts as shown once OpenArc shows its view. Chromium otherwise counts a
  // page as on screen until it has been shown once, and the videos of tabs restored behind the shown one
  // would start playing at launch.
  content::WebContents::CreateParams params(profile);
  params.initially_hidden = true;
  std::unique_ptr<content::WebContents> made = content::WebContents::Create(params);
  content::WebContents* contents = made.get();
  g_adding_own_page = true;
  host->browser()->GetTabStripModel()->AppendWebContents(std::move(made), /*foreground=*/false);
  g_adding_own_page = false;
  [self contentsCreated:contents];
  NSString* url = _pendingURL;
  _pendingURL = nil;
  if (url.length) {
    const BOOL hadPage = _hasPage;
    [self loadWithUrlString:url];
    // The blank page a tab's page starts on is no page of its own.
    if (url == _startURL) {
      _hasPage = hadPage;
    }
  }
}

- (void)adoptContents:(content::WebContents*)contents {
  _hasPage = YES;
  [self contentsCreated:contents];
  [self pageTitleChanged];
}

- (content::WebContents*)contents {
  return _contents;
}

- (void)contentsCreated:(content::WebContents*)contents {
  _contents = contents;
  contents->SetUserData(views::OpenArcHostedPageKey(), std::make_unique<base::SupportsUserData::Data>());
  _observer = std::make_unique<PageObserver>(contents, self);
  PagesByContents()[contents] = self;
  Profile* profile = Profile::FromBrowserContext(contents->GetBrowserContext());
  Downloads().Watch(profile->GetOriginalProfile());
  CaptureWatch::Start();
  if (profile->IsOffTheRecord()) {
    Downloads().Watch(profile);
  }
  if (_audioMuted) {
    SetTabAudioMuted(contents, true, TabMutedReason::kAudioIndicator, std::string());
  }
  NSView* page = contents->GetNativeView().GetNativeNSView();
  [page removeFromSuperview];
  // Chromium removes the outgoing renderer view on a later run-loop turn.
  // Its layer-hosting WebContents view otherwise cross-fades the new frame
  // with the old one, even when the old page was just the initial blank.
  CALayer* layer = page.layer;
  if (layer && !layer.actions[@"sublayers"]) {
    NSMutableDictionary* actions =
        [NSMutableDictionary dictionaryWithDictionary:layer.actions ?: @{}];
    actions[@"sublayers"] = [NSNull null];
    layer.actions = actions;
  }
  page.frame = _container.bounds;
  page.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
  [_container addSubview:page];
  // A page made hidden (a background tab) gets a hidden view, which Chrome's own view host would unhide as it
  // attaches the page. OpenArc's pages never attach there, so the page shows and hides with OpenArc's container.
  page.hidden = NO;
  [self pageAddressChanged];
  [self pageLoadingChanged];
  [self applyAutoResize];
  if (_pendingFocus) {
    _pendingFocus = NO;
    [self focus];
  }
}

#pragma mark Page events

- (void)pageTitleChanged {
  if (!_contents) {
    return;
  }
  // The blank page a page starts on, and stays on when the first address loads nothing, has no title: Chrome's
  // would be "about:blank", and the tab keeps its own, as on CEF.
  if (!_hasPage) {
    return;
  }
  NSString* title = base::SysUTF16ToNSString(_contents->GetTitle());
  if ([title isEqualToString:_title]) {
    return;
  }
  _title = title;
  [_delegate webKitPageDidChangeTitle:self];
}

- (void)pageAddressChanged {
  [self reportAddressShowingBlank:NO];
}

// A frame's new document starts: the app's scripts for it run in the page's own world, as CEF's tabs run them when
// a load starts.
- (void)pageDocumentStarted:(content::RenderFrameHost*)frame {
  SEL selector = @selector(chromePage:scriptsForDocumentInFrameWithURLString:documentURLString:mainFrame:);
  if (!frame || ![_delegate respondsToSelector:selector]) {
    return;
  }
  NSString* frameURL = NS(frame->GetLastCommittedURL().spec());
  NSString* documentURL = NS(frame->GetOutermostMainFrame()->GetLastCommittedURL().spec());
  NSArray<NSString*>* scripts = [_delegate chromePage:self
               scriptsForDocumentInFrameWithURLString:frameURL
                                    documentURLString:documentURL
                                            mainFrame:frame->GetParentOrOuterDocument() == nullptr];
  for (NSString* script in scripts) {
    frame->ExecuteJavaScriptForTests(base::SysNSStringToUTF16(script), base::NullCallback(),
                                     content::ISOLATED_WORLD_ID_GLOBAL);
  }
}

// The page's first, empty document has no address of its own; once another page wrote into it, the tab shows
// about:blank, as Chrome's address bar does, and not the address still loading.
- (void)pageAddressChangedShowingBlank {
  [self reportAddressShowingBlank:YES];
}

- (void)reportAddressShowingBlank:(BOOL)showsBlank {
  if (!_contents) {
    return;
  }
  GURL visible = _contents->GetVisibleURL();
  if (visible.is_empty()) {
    if (!showsBlank || !_contents->GetController().GetPendingEntry()) {
      return;
    }
    visible = GURL(url::kAboutBlankURL);
  }
  NSString* url = NS(visible.spec());
  if ([url isEqualToString:_currentURL]) {
    return;
  }
  _currentURL = url;
  if (self.isExtensionPage) {
    if (PageHost* host = HostOf(_contents)) {
      host->ReleaseActiveExtensionPage(_contents);
    }
  }
  [_delegate webKitPageDidChangeURL:self];
}

- (void)pageLoadingChanged {
  if (!_contents) {
    return;
  }
  content::NavigationController& history = _contents->GetController();
  BOOL loading = _contents->IsLoading();
  BOOL back = history.CanGoBack();
  BOOL forward = history.CanGoForward();
  if (loading != _isLoading) {
    _isLoading = loading;
    [_delegate webKitPageDidChangeLoading:self];
  }
  if (back != _canGoBack || forward != _canGoForward) {
    _canGoBack = back;
    _canGoForward = forward;
    [_delegate webKitPageDidChangeNavigationState:self];
  }
}

- (void)pageSecurityChanged {
  if ([_delegate respondsToSelector:@selector(webKitPageDidChangeSecurityState:)]) {
    [_delegate webKitPageDidChangeSecurityState:self];
  }
}

- (void)pageFavicon:(NSString*)urlString {
  [_delegate webKitPage:self didChangeFaviconURLString:urlString];
}

- (void)pageFindResult:(const find_in_page::FindNotificationDetails&)details {
  [_delegate chromePage:self
         didFindMatches:details.number_of_matches()
          activeOrdinal:details.active_match_ordinal()
            finalUpdate:details.final_update()];
}

- (void)pageMediaChanged {
  if (!_observer) {
    return;
  }
  BOOL audible = _observer->audible();
  BOOL playing = _observer->playing();
  BOOL paused = _observer->paused();
  BOOL video = _observer->video();
  if (audible == _reportedAudible && playing == _reportedPlaying && paused == _reportedPaused &&
      video == _reportedVideo) {
    return;
  }
  _reportedAudible = audible;
  _reportedPlaying = playing;
  _reportedPaused = paused;
  _reportedVideo = video;
  [_delegate webKitPage:self didChangeMediaAudible:audible playing:playing paused:paused video:video title:@""];
}

- (void)pagePictureInPictureChanged:(BOOL)active {
  if ([_delegate respondsToSelector:@selector(chromePage:didChangePictureInPicture:)]) {
    [_delegate chromePage:self didChangePictureInPicture:active];
  }
}

- (void)pageFocused {
  if (_contents) {
    LastPages()[_contents->GetBrowserContext()] = self;
  }
  // Once Chrome is done with what it was doing: focus also comes back in the middle of a tab strip change. An
  // extension popup's Settings opens the options page as a tab; Chrome closes the popup while that tab goes in,
  // OpenArc's window becomes key again, its page takes focus, and activating it there hits TabStripModel's
  // reentrancy CHECK. Only for the page focused last: an earlier one, made Chrome's active tab after another took
  // the focus, would take it back, and the two would trade it. Based on Cra (MIT License).
  g_last_focused_page = self;
  OpenArcChromePage* __weak weakSelf = self;
  Later(base::BindOnce(^{
    OpenArcChromePage* page = weakSelf;
    if (!page || page != g_last_focused_page) {
      return;
    }
    [page followFocus];
  }));
}

- (void)followFocus {
  if (_contents) {
    if (PageHost* host = HostOf(_contents)) {
      // The hidden window rides along with the page's window whether or not that window is key: dialogs and
      // bubbles anchor to it.
      host->FollowWindow(_container.window);
      // Chrome's active tab follows the page in use, so extensions see the tab the user is on; only in a key
      // window, where the page takes the keys.
      TabStripModel* tabs = host->browser()->GetTabStripModel();
      int index = tabs->GetIndexOfWebContents(_contents);
      if (_container.window.isKeyWindow && index != TabStripModel::kNoTab && tabs->active_index() != index &&
          !self.isExtensionPage) {
        tabs->ActivateTabAt(index);
      }
    }
  }
  [_delegate webKitPageDidBecomeFocused:self];
}

// A Peek panel cannot be main. Its page follows the browser window that owns the card, including when
// --no-activate leaves the app without a main window. Other panels keep the usual window check.
- (BOOL)canActivateInChrome {
  NSWindow* window = _container.window;
  if (!window || self.isExtensionPage) {
    return NO;
  }
  id<BrowserChromePageDelegate> delegate = _delegate;
  if ([delegate respondsToSelector:@selector(chromePageActivationWindow:)]) {
    window = [delegate chromePageActivationWindow:self];
  }
  return window.canBecomeMainWindow && (!NSApp.mainWindow || NSApp.mainWindow == window);
}

// Permissions and extensions use the active tab of the page's profile. A card may have been hidden or
// another window may have become main by the time Chrome can change its tab strip.
- (void)activateInChrome {
  if (!_contents || ![self canActivateInChrome]) {
    return;
  }
  OpenArcChromePage* __weak weakSelf = self;
  Later(base::BindOnce(^{
    OpenArcChromePage* page = weakSelf;
    content::WebContents* contents = page ? page.contents : nullptr;
    PageHost* host = contents ? HostOf(contents) : nullptr;
    if (!host || contents->GetVisibility() != content::Visibility::VISIBLE || ![page canActivateInChrome]) {
      return;
    }
    host->SetShown(contents);
    // A foreground tab can be selected while the address field has the keyboard or the app
    // is behind another app. Extension actions still target this page. Use the same profile,
    // visibility and activation checks as the tab strip, without moving keyboard focus.
    LastPages()[contents->GetBrowserContext()] = page;
    // The hidden window rides along from the moment the page shows, not only once the page takes the keyboard
    // (followFocus): what Chrome anchors to it (the print preview, a permission bubble) shows over OpenArc's
    // window also when the keyboard is elsewhere, in the sidebar or with OpenArc behind another app.
    host->FollowWindow(page->_container.window);
    TabStripModel* tabs = host->browser()->GetTabStripModel();
    int index = tabs->GetIndexOfWebContents(contents);
    if (index != TabStripModel::kNoTab && tabs->active_index() != index) {
      tabs->ActivateTabAt(index);
    }
  }));
}

- (void)pageRenderProcessGone:(int)status {
  [_delegate chromePage:self renderProcessTerminatedWithErrorCode:status];
}

- (void)pageDestroyed {
  if (_contents) {
    PagesByContents().erase(_contents);
    ReleaseIdlePrivateHostLater(_contents);
  }
  _observer.reset();
  _session.reset();
  _contents = nullptr;
  if (!_closed) {
    // Chrome closed the page itself: the page's script (window.close()) or an extension. A page Chrome
    // closes as it quits keeps its tab for the next launch.
    _closed = YES;
    if (!g_quitting && !browser_shutdown::IsTryingToQuit() && !browser_shutdown::HasShutdownStarted()) {
      [_delegate webKitPageDidRequestClose:self];
    }
  }
}

- (void)pageCloseCanceled {
  if (!_closeRequested) {
    return;
  }
  _closeRequested = NO;
  id<BrowserChromePageDelegate> delegate = _delegate;
  if ([delegate respondsToSelector:@selector(chromePageDidCancelClose:)]) {
    [delegate chromePageDidCancelClose:self];
  }
}

- (void)reportDownload:(NSDictionary<NSString*, id>*)info {
  [_delegate chromePage:self didUpdateDownload:info];
}

#pragma mark BrowserPeerPage

- (NSView*)view {
  return _container;
}

- (NSString*)title {
  return _title.length ? _title : _currentURL;
}

- (NSString*)urlString {
  return _currentURL ?: @"";
}

- (BOOL)isLoading {
  return _isLoading;
}

- (BOOL)canGoBack {
  return _canGoBack;
}

- (BOOL)canGoForward {
  return _canGoForward;
}

- (BOOL)isFullscreen {
  return _inPageFullscreen;
}

- (double)zoomLevel {
  return _contents ? zoom::ZoomController::GetZoomLevelForWebContents(_contents) : 0;
}

- (NSArray<NSDictionary<NSString*, NSString*>*>*)navigationEntries {
  NSMutableArray* entries = [NSMutableArray array];
  if (!_contents) {
    return entries;
  }
  content::NavigationController& history = _contents->GetController();
  for (int i = 0; i < history.GetEntryCount(); ++i) {
    content::NavigationEntry* entry = history.GetEntryAtIndex(i);
    [entries addObject:@{
      @"url" : NS(entry->GetURL().spec()),
      @"title" : base::SysUTF16ToNSString(entry->GetTitleForDisplay()),
    }];
  }
  return entries;
}

- (NSInteger)currentNavigationIndex {
  return _contents ? _contents->GetController().GetCurrentEntryIndex() : 0;
}

- (NSArray<NSData*>*)certificateChain {
  NSMutableArray<NSData*>* chain = [NSMutableArray array];
  content::NavigationEntry* entry = _contents ? _contents->GetController().GetLastCommittedEntry() : nullptr;
  if (!entry || !entry->GetSSL().certificate) {
    return chain;
  }
  const net::X509Certificate* certificate = entry->GetSSL().certificate.get();
  base::span<const uint8_t> leaf = net::x509_util::CryptoBufferAsSpan(certificate->cert_buffer());
  [chain addObject:[NSData dataWithBytes:leaf.data() length:leaf.size()]];
  for (const auto& buffer : certificate->intermediate_buffers()) {
    base::span<const uint8_t> bytes = net::x509_util::CryptoBufferAsSpan(buffer.get());
    [chain addObject:[NSData dataWithBytes:bytes.data() length:bytes.size()]];
  }
  return chain;
}

- (NSInteger)securityLevel {
  // A security notification can precede the address callback. Only report a verdict for the URL the delegate
  // sees in urlString. The address callback reads the level again after updating _currentURL.
  if (!_contents || ![_currentURL isEqualToString:NS(_contents->GetVisibleURL().spec())]) {
    return 0;
  }
  return static_cast<NSInteger>(chrome_security_state::GetSecurityLevel(_contents.get()));
}

- (NSString*)tabCaptureID {
  std::string id = openarc::TabCaptureID(_contents);
  return id.empty() ? nil : NS(id);
}

- (BOOL)shareTabInstead:(id)page {
  if (![page isKindOfClass:[OpenArcChromePage class]]) {
    return NO;
  }
  return openarc::ShareTabInstead(_contents, [(OpenArcChromePage*)page contents]);
}

- (BOOL)hasPasskeyForRelyingParty:(NSString*)relyingParty credentialIDs:(NSArray<NSData*>*)credentialIDs {
  if (!_contents || !relyingParty.length) {
    return NO;
  }
  const device::fido::mac::TouchIdCredentialStore store(
      ChromeWebAuthenticationDelegate::TouchIdAuthenticatorConfigForProfile(
          Profile::FromBrowserContext(_contents->GetBrowserContext())));
  if (!credentialIDs.count) {
    const auto found = store.FindResidentCredentials(UTF8(relyingParty));
    return found && !found->empty();
  }
  std::vector<device::PublicKeyCredentialDescriptor> wanted;
  for (NSData* credentialID in credentialIDs) {
    const auto bytes = base::apple::NSDataToSpan(credentialID);
    wanted.emplace_back(device::CredentialType::kPublicKey, std::vector<uint8_t>(bytes.begin(), bytes.end()));
  }
  const auto found = store.FindCredentialsFromCredentialDescriptorList(UTF8(relyingParty), wanted);
  return found && !found->empty();
}

- (int)rendererProcessID {
  if (!_contents) {
    return 0;
  }
  content::RenderProcessHost* process = _contents->GetPrimaryMainFrame()->GetProcess();
  return process && process->GetProcess().IsValid() ? process->GetProcess().Pid() : 0;
}

- (void)loadWithUrlString:(NSString*)urlString {
  if (!_contents) {
    _pendingURL = [urlString copy];
    return;
  }
  GURL url(UTF8(urlString));
  if (!url.is_valid() || !openarc::OpensInTab(_contents->GetBrowserContext(), url)) {
    return;
  }
  _hasPage = YES;
  content::NavigationController::LoadURLParams params(url);
  params.transition_type = ui::PageTransitionFromInt(ui::PAGE_TRANSITION_TYPED | ui::PAGE_TRANSITION_FROM_ADDRESS_BAR);
  params.should_replace_current_entry = openarc::ReplacesBlankStart(_contents->GetController());
  _contents->GetController().LoadURLWithParams(params);
  [self pageAddressChanged];
}

- (void)goBack {
  if (_contents && _contents->GetController().CanGoBack()) {
    _contents->GetController().GoBack();
  }
}

- (void)goForward {
  if (_contents && _contents->GetController().CanGoForward()) {
    _contents->GetController().GoForward();
  }
}

- (void)goToHistoryOffset:(NSInteger)offset {
  if (_contents && _contents->GetController().CanGoToOffset(static_cast<int>(offset))) {
    _contents->GetController().GoToOffset(static_cast<int>(offset));
  }
}

- (void)reloadWithIgnoringCache:(BOOL)ignoringCache {
  if (!_contents) {
    return;
  }
  content::NavigationController& controller = _contents->GetController();
  // A new address still loading is what the tab shows: it loads again. Chrome's reload would drop it for the
  // last committed page, the empty first document of a tab that never finished a load.
  content::NavigationEntry* pending = controller.GetPendingEntry();
  if (pending && controller.GetPendingEntryIndex() == -1 && pending->GetURL().is_valid() &&
      !pending->GetHasPostData()) {
    content::NavigationController::LoadURLParams params(pending->GetURL());
    params.transition_type = pending->GetTransitionType();
    params.referrer = pending->GetReferrer();
    controller.LoadURLWithParams(params);
    return;
  }
  controller.Reload(ignoringCache ? content::ReloadType::BYPASSING_CACHE : content::ReloadType::NORMAL, true);
}

- (void)stopLoading {
  if (_contents) {
    _contents->Stop();
  }
}

- (void)focus {
  if (!_contents) {
    _pendingFocus = YES;
    return;
  }
  _contents->Focus();
}

- (void)evaluate:(NSString*)script completion:(void (^)(NSString*))completion {
  void (^done)(NSString*) = [completion copy];
  if (!_contents) {
    done(nil);
    return;
  }
  _contents->GetPrimaryMainFrame()->ExecuteJavaScriptForTests(
      base::SysNSStringToUTF16(script), base::BindOnce(^(base::Value value) {
        done(TextOfValue(value));
      }),
      content::ISOLATED_WORLD_ID_GLOBAL);
}

- (void)fillPasswordInFrame:(NSString*)frameID
                  urlPrefix:(NSString*)urlPrefix
                   username:(NSString*)username
                   password:(NSString*)password {
  if (!_contents) {
    return;
  }
  content::RenderFrameHost* frame = frameID.length ? FrameWithID(frameID) : _contents->GetPrimaryMainFrame();
  if (!frame || content::WebContents::FromRenderFrameHost(frame) != _contents) {
    return;
  }
  // Compare the frame's current security origin, including the effective port.
  // A sandboxed frame with an opaque origin cannot receive a stored sign-in.
  const GURL approved(UTF8(urlPrefix));
  if (!approved.is_valid() || !approved.SchemeIsHTTPOrHTTPS() ||
      !frame->GetLastCommittedURL().SchemeIsHTTPOrHTTPS() ||
      frame->GetLastCommittedOrigin() != url::Origin::Create(approved)) {
    return;
  }
  base::ListValue arguments;
  arguments.Append(UTF8(username));
  arguments.Append(UTF8(password));
  std::optional<std::string> json = base::WriteJson(arguments);
  if (!json) {
    return;
  }
  // The JSON array's brackets become the call's parentheses.
  const std::string call = std::string(kPasswordFillScript) + "(" + json->substr(1, json->size() - 2) + ")";
  frame->ExecuteJavaScriptInIsolatedWorld(base::UTF8ToUTF16(call), base::NullCallback(),
                                          ISOLATED_WORLD_ID_CHROME_INTERNAL);
}

- (void)executeDevToolsMethod:(NSString*)method
                       params:(NSString*)paramsJSON
                   completion:(void (^)(NSString*))completion {
  if (!_contents) {
    void (^done)(NSString*) = [completion copy];
    dispatch_async(dispatch_get_main_queue(), ^{
      done(nil);
    });
    return;
  }
  if (!_session) {
    _session = std::make_unique<openarc::PageSession>(_contents);
  }
  _session->Send(UTF8(method), UTF8(paramsJSON), completion);
}

- (void)find:(NSString*)text forward:(BOOL)forward matchCase:(BOOL)matchCase {
  [self findText:text forward:forward matchCase:matchCase findNext:YES];
}

- (void)findText:(NSString*)text forward:(BOOL)forward matchCase:(BOOL)matchCase findNext:(BOOL)findNext {
  auto* find = _contents ? find_in_page::FindTabHelper::FromWebContents(_contents) : nullptr;
  if (!find) {
    return;
  }
  find->StartFinding(base::SysNSStringToUTF16(text), forward, matchCase, /*find_match=*/true);
}

- (void)stopFinding {
  [self stopFindingClearingSelection:NO];
}

- (void)stopFindingClearingSelection:(BOOL)clearSelection {
  auto* find = _contents ? find_in_page::FindTabHelper::FromWebContents(_contents) : nullptr;
  if (find) {
    find->StopFinding(clearSelection ? find_in_page::SelectionAction::kClear
                                     : find_in_page::SelectionAction::kKeep);
  }
}

- (void)setAudioMuted:(BOOL)muted {
  _audioMuted = muted;
  if (_contents) {
    SetTabAudioMuted(_contents, muted, TabMutedReason::kAudioIndicator, std::string());
  }
}

- (void)setMediaVolume:(double)volume {
  _mediaVolume = volume;
  NSString* script = [NSString
      stringWithFormat:@"document.querySelectorAll('audio,video').forEach(function(m){m.volume=%g;})", volume];
  [self evaluate:script
      completion:^(NSString*){
      }];
}

- (void)controlMedia:(NSString*)action {
  content::MediaSession* session = _contents ? content::MediaSession::Get(_contents) : nullptr;
  if (!session) {
    return;
  }
  if ([action isEqualToString:@"play"]) {
    session->Resume(content::MediaSession::SuspendType::kUI);
  } else if ([action isEqualToString:@"pause"]) {
    session->Suspend(content::MediaSession::SuspendType::kUI);
  } else if ([action isEqualToString:@"previoustrack"]) {
    session->PreviousTrack();
  } else if ([action isEqualToString:@"nexttrack"]) {
    session->NextTrack();
  }
}

- (void)setPictureInPicture:(BOOL)active {
  if (!_contents) {
    return;
  }
  // The request needs a user gesture, which a tab switch is.
  _contents->GetPrimaryMainFrame()->ExecuteJavaScriptWithUserGestureForTests(
      active ? u"(function(){if(document.pictureInPictureElement)return;"
               u"var v=Array.from(document.querySelectorAll('video')).find(function(e){"
               u"return !e.paused&&!e.ended&&e.readyState>2&&!e.disablePictureInPicture;});"
               u"if(v)v.requestPictureInPicture().catch(function(){});})()"
             : u"(function(){if(document.pictureInPictureElement)"
               u"document.exitPictureInPicture().catch(function(){});})()",
      base::NullCallback(), content::ISOLATED_WORLD_ID_GLOBAL);
}

- (void)downloadImageAtURLString:(NSString*)urlString completion:(void (^)(NSData* _Nullable png))completion {
  void (^done)(NSData*) = [completion copy];
  const GURL url(UTF8(urlString));
  if (!_contents || !url.is_valid()) {
    done(nil);
    return;
  }
  // At the image's own size, from the page's profile and cache, as the page shows it.
  _contents->DownloadImage(
      url, /*is_favicon=*/false, /*preferred_size=*/gfx::Size(), /*max_bitmap_size=*/0, /*bypass_cache=*/false,
      base::BindOnce(
          [](void (^done)(NSData*), int, int, const GURL&, const std::vector<SkBitmap>& bitmaps,
             const std::vector<gfx::Size>&) {
            if (bitmaps.empty()) {
              done(nil);
              return;
            }
            std::optional<std::vector<uint8_t>> png =
                gfx::PNGCodec::EncodeBGRASkBitmap(bitmaps.front(), /*discard_transparency=*/false);
            done(png ? [NSData dataWithBytes:png->data() length:png->size()] : nil);
          },
          done));
}

- (void)togglePictureInPicture {
  if (!_contents) {
    return;
  }
  _contents->GetPrimaryMainFrame()->ExecuteJavaScriptWithUserGestureForTests(
      u"(function(){if(document.pictureInPictureElement){document.exitPictureInPicture();return;}"
      u"var v=Array.from(document.querySelectorAll('video')).find(function(e){return !e.paused;})"
      u"||document.querySelector('video');if(v)v.requestPictureInPicture();})()",
      base::NullCallback(), content::ISOLATED_WORLD_ID_GLOBAL);
}

- (void)exitFullscreen {
  if (_contents) {
    _contents->ExitFullscreen(/*will_cause_resize=*/true);
  }
}

- (void)selectedTextWithCompletion:(void (^)(NSString*))completion {
  void (^done)(NSString*) = [completion copy];
  [self evaluate:@"window.getSelection().toString()"
      completion:^(NSString* text) {
        done(text.length ? text : nil);
      }];
}

- (void)capturePictureWithCompletion:(void (^)(NSData*))completion {
  [self capturePictureWithFraction:CGRectMake(0, 0, 1, 1) completion:completion];
}

- (void)capturePictureWithFraction:(CGRect)fraction completion:(void (^)(NSData*))completion {
  void (^done)(NSData*) = [completion copy];
  content::RenderWidgetHostView* view = _contents ? _contents->GetRenderWidgetHostView() : nullptr;
  if (!view) {
    done(nil);
    return;
  }
  gfx::Size size = view->GetViewBounds().size();
  gfx::Rect source(static_cast<int>(fraction.origin.x * size.width()),
                   static_cast<int>(fraction.origin.y * size.height()),
                   static_cast<int>(fraction.size.width * size.width()),
                   static_cast<int>(fraction.size.height * size.height()));
  if (source.IsEmpty()) {
    done(nil);
    return;
  }
  view->CopyFromSurface(source, gfx::Size(), base::Seconds(5),
                        base::BindOnce(^(const content::CopyFromSurfaceResult& result) {
                          done(result.has_value() ? PNGData(result->bitmap) : nil);
                        }));
}

- (void)capturePreviewWithMaximumPixelWidth:(CGFloat)pixelWidth completion:(void (^)(NSData*))completion {
  void (^done)(NSData*) = [completion copy];
  content::RenderWidgetHostView* view = _contents ? _contents->GetRenderWidgetHostView() : nullptr;
  gfx::Size size = view ? view->GetViewBounds().size() : gfx::Size();
  if (size.IsEmpty() || pixelWidth < 1) {
    done(nil);
    return;
  }
  // The compositor scales the copy, so only a small bitmap reaches PNG encoding.
  const float scale = view->GetDeviceScaleFactor();
  const double width = std::min<double>(pixelWidth, size.width() * scale);
  gfx::Size output(static_cast<int>(width),
                   std::max(1, static_cast<int>(width * size.height() / size.width())));
  view->CopyFromSurface(gfx::Rect(size), output, base::Seconds(5),
                        base::BindOnce(^(const content::CopyFromSurfaceResult& result) {
                          done(result.has_value() ? PNGData(result->bitmap) : nil);
                        }));
}

- (void)print {
  if (_contents) {
    printing::StartPrint(_contents, /*print_preview_disabled=*/false, /*has_selection=*/false);
  }
}

// Chrome's Cast dialog, over the page (patches/cast-dialog.patch).
- (void)cast {
  if (!_contents) {
    return;
  }
  if (auto* cast = media_router::MediaRouterDialogController::GetOrCreateForWebContents(_contents)) {
    cast->ShowMediaRouterDialog(media_router::MediaRouterDialogActivationLocation::OVERFLOW_MENU);
  }
}

- (NSInteger)translateToLanguage:(NSString*)language {
  if (!_contents || language.length == 0) {
    return 0;
  }
  auto* client = ChromeTranslateClient::FromWebContents(_contents);
  if (!client || !client->IsTranslatableURL(_contents->GetLastCommittedURL())) {
    return 0;
  }
  const std::string target = UTF8(language);
  std::string source = client->GetLanguageState().source_language();
  if (source == target) {
    return 2;
  }
  if (source.empty()) {
    source = language_detection::kUnknownLanguageCode;
  }
  client->GetTranslateManager()->TranslatePage(source, target, /*triggered_from_menu=*/true,
                                               translate::TranslationType::kManualUiInitialTranslation);
  return 1;
}

- (void)revertTranslation {
  auto* client = _contents ? ChromeTranslateClient::FromWebContents(_contents) : nullptr;
  if (client && client->GetLanguageState().IsPageTranslated()) {
    client->GetTranslateManager()->RevertTranslation();
  }
}

- (NSInteger)translationState {
  auto* client = _contents ? ChromeTranslateClient::FromWebContents(_contents) : nullptr;
  if (!client) {
    return 0;
  }
  const translate::LanguageState& state = client->GetLanguageState();
  if (state.IsPageTranslated()) {
    return 2;
  }
  return state.translation_pending() ? 1 : 0;
}

// An extension's own page, by the address the app opened it at too: it is shown before it loads.
- (BOOL)isExtensionPage {
  return [_startURL hasPrefix:@"chrome-extension:"] || [_currentURL hasPrefix:@"chrome-extension:"] ||
         (_contents && (_contents->GetLastCommittedURL().SchemeIs("chrome-extension") ||
                        _contents->GetVisibleURL().SchemeIs("chrome-extension")));
}

- (void)setAutoResizeMinSize:(NSSize)minSize maxSize:(NSSize)maxSize {
  _autoResizeMin = minSize;
  _autoResizeMax = maxSize;
  [self applyAutoResize];
}

// Each new view of the page (a navigation to another process gives it one) sizes itself too.
- (void)applyAutoResize {
  content::RenderWidgetHostView* view = _contents ? _contents->GetRenderWidgetHostView() : nullptr;
  if (!view || _autoResizeMax.width <= 0) {
    return;
  }
  view->EnableAutoResize(gfx::Size(_autoResizeMin.width, _autoResizeMin.height),
                         gfx::Size(_autoResizeMax.width, _autoResizeMax.height));
}

- (BOOL)runsUnloadHandlersOnClose {
  return !_closed && _contents && _contents->NeedToFireBeforeUnloadOrUnloadEvents();
}

- (void)deliverBridgeMessage:(NSString*)json
                     channel:(NSString*)channel
                     frameID:(NSString*)frameID
                   urlPrefix:(NSString*)urlPrefix {
  if (!_contents) {
    return;
  }
  content::RenderFrameHost* frame = frameID.length ? FrameWithID(frameID) : _contents->GetPrimaryMainFrame();
  if (!frame || content::WebContents::FromRenderFrameHost(frame) != _contents) {
    return;
  }
  // The frame may have gone somewhere else since the question: it gets nothing then.
  if (urlPrefix.length) {
    const std::string url = frame->GetLastCommittedURL().spec();
    const std::string prefix = UTF8(urlPrefix);
    if (url.rfind(prefix, 0) != 0 ||
        (url.size() > prefix.size() && url[prefix.size()] != '/' && url[prefix.size()] != ':')) {
      return;
    }
  }
  openarc::DeliverToFrame(frame, UTF8(channel), UTF8(json));
}

- (BOOL)savePageToPath:(NSString*)path format:(NSInteger)format {
  if (!_contents || path.length == 0) {
    return NO;
  }
  const base::FilePath file(UTF8(path));
  const content::SavePageType type = format == 1   ? content::SAVE_PAGE_TYPE_AS_MHTML
                                     : format == 2 ? content::SAVE_PAGE_TYPE_AS_ONLY_HTML
                                                   : content::SAVE_PAGE_TYPE_AS_COMPLETE_HTML;
  // A complete page keeps its files in "<name>_files" beside it, as Chrome names the folder.
  const base::FilePath files = file.DirName().Append(file.BaseName().RemoveExtension().value() + "_files");
  return _contents->SavePage(file, files, type);
}

- (NSInteger)contentSettingForURLString:(NSString*)urlString kind:(NSString*)kind {
  std::optional<ContentSettingsType> type = ContentSettingsTypeOfKind(kind);
  HostContentSettingsMap* map =
      _contents ? HostContentSettingsMapFactory::GetForProfile(_contents->GetBrowserContext()) : nullptr;
  if (!type || !map) {
    return -1;
  }
  if (urlString.length == 0) {
    return map->GetDefaultContentSetting(*type);
  }
  GURL url(UTF8(urlString));
  return url.is_valid() ? map->GetContentSetting(url, url, *type) : CONTENT_SETTING_DEFAULT;
}

- (void)setContentSetting:(NSInteger)value forURLString:(NSString*)urlString kind:(NSString*)kind {
  std::optional<ContentSettingsType> type = ContentSettingsTypeOfKind(kind);
  HostContentSettingsMap* map =
      _contents ? HostContentSettingsMapFactory::GetForProfile(_contents->GetBrowserContext()) : nullptr;
  if (!type || !map || value < CONTENT_SETTING_DEFAULT || value >= CONTENT_SETTING_NUM_SETTINGS) {
    return;
  }
  const auto setting = static_cast<ContentSetting>(value);
  if (urlString.length == 0) {
    map->SetDefaultContentSetting(*type, setting);
    return;
  }
  GURL url(UTF8(urlString));
  if (url.is_valid()) {
    map->SetContentSettingDefaultScope(url, url, *type, setting);
  }
}

- (BOOL)closeRunningUnloadHandlers {
  if (_closed || !_contents || !_contents->NeedToFireBeforeUnloadOrUnloadEvents()) {
    return NO;
  }
  PageHost* host = HostOf(_contents);
  TabStripModel* tabs = host ? host->browser()->GetTabStripModel() : nullptr;
  int index = tabs ? tabs->GetIndexOfWebContents(_contents) : TabStripModel::kNoTab;
  if (index == TabStripModel::kNoTab) {
    return NO;
  }
  // Chrome's own tab close: the unload controller runs beforeunload (its dialog shows over the page) and then
  // pagehide and unload, and the page goes once they are done (pageDestroyed). A kept page stays
  // (pageCloseCanceled).
  _closeRequested = YES;
  tabs->CloseWebContentsAt(index, TabCloseTypes::CLOSE_USER_GESTURE);
  return YES;
}

- (void)close {
  if (_closed) {
    return;
  }
  _closed = YES;
  _delegate = nil;
  content::WebContents* contents = _contents;
  if (!contents) {
    return;
  }
  PagesByContents().erase(contents);
  _observer.reset();
  _session.reset();
  _contents = nullptr;
  ReleaseIdlePrivateHostLater(contents);
  if (PageHost* host = HostOf(contents)) {
    host->Destroy(contents);
  }
}

#pragma mark BrowserChromePage

- (void)setZoomLevel:(double)zoomLevel {
  if (auto* zoom = _contents ? zoom::ZoomController::FromWebContents(_contents) : nullptr) {
    zoom->SetZoomLevel(zoomLevel);
  }
}

- (void)showDevToolsPanel:(NSString*)panel {
  if (!_contents) {
    return;
  }
  if ([panel isEqualToString:@"console"]) {
    DevToolsWindow::OpenDevToolsWindow(_contents, DevToolsToggleAction::ShowConsolePanel(),
                                       DevToolsOpenedByAction::kMainMenuOrMainShortcut);
  } else if ([panel isEqualToString:@"inspect"]) {
    DevToolsWindow::OpenDevToolsWindow(_contents, DevToolsToggleAction::Inspect(),
                                       DevToolsOpenedByAction::kMainMenuOrMainShortcut);
  } else if (DevToolsWindow* open = DevToolsWindow::GetInstanceForInspectedWebContents(_contents)) {
    // Developer Tools toggle, as in Chrome: their window closes as Chrome closes it, beforeunload included.
    // Only a DevTools window can be one; Chrome CHECKs that before asking.
    GlobalBrowserCollection::GetInstance()->ForEach([open](BrowserWindowInterface* browser) {
      if (browser->GetType() != BrowserWindowInterface::Type::TYPE_DEVTOOLS ||
          DevToolsWindow::AsDevToolsWindow(browser) != open) {
        return true;
      }
      browser->GetWindow()->Close();
      return false;
    });
  } else {
    DevToolsWindow::OpenDevToolsWindow(_contents, DevToolsToggleAction::Show(),
                                       DevToolsOpenedByAction::kMainMenuOrMainShortcut);
  }
}

- (void)setPageVisible:(BOOL)visible {
  // Chrome follows the page view's own visibility in OpenArc's window; a shown page becomes Chrome's active tab.
  if (visible) {
    [self activateInChrome];
  }
}

- (BOOL)sendAction:(SEL)action {
  content::RenderWidgetHostView* view = _contents ? _contents->GetRenderWidgetHostView() : nullptr;
  NSView* target = view ? view->GetNativeView().GetNativeNSView() : nil;
  if (!target) {
    return NO;
  }
  return [NSApp sendAction:action to:target from:nil];
}

@end
