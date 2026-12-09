// OpenArc's pages on Windows and Linux; see embed_page.h. The hidden Browser follows the macOS layer
// (chrome_page.mm); the widget set-up follows CEF's native widget delegate
// (libcef/browser/native/native_widget_delegate.cc, BSD license).

#include "openarc/embed_page.h"

#include <algorithm>
#include <map>
#include <memory>
#include <optional>
#include <set>
#include <string>
#include <string_view>
#include <utility>
#include <variant>
#include <vector>

#include "base/compiler_specific.h"
#include "base/functional/bind.h"
#include "base/files/file_path.h"
#include "base/json/json_writer.h"
#include "base/memory/raw_ptr.h"
#include "base/memory/weak_ptr.h"
#include "base/no_destructor.h"
#include "base/scoped_observation.h"
#include "base/strings/string_number_conversions.h"
#include "base/strings/utf_string_conversions.h"
#include "base/task/single_thread_task_runner.h"
#include "base/values.h"
#include "build/build_config.h"
#include "chrome/browser/download/download_prefs.h"
#include "chrome/browser/lifetime/browser_shutdown.h"
#include "chrome/browser/openarc_engine_hooks.h"
#include "chrome/browser/openarc_permission_hooks.h"
#include "chrome/common/chrome_isolated_world_ids.h"
#include "chrome/browser/profiles/profile.h"
#include "chrome/browser/ui/browser_window/public/browser_window_interface.h"
#include "chrome/browser/ui/browser_window/public/create_browser_window.h"
#include "chrome/browser/ui/tabs/tab_enums.h"
#include "ui/base/base_window.h"
#include "chrome/browser/ui/tabs/tab_muted_utils.h"
#include "chrome/browser/ui/tabs/tab_strip_model.h"
#include "chrome/browser/ui/tabs/tab_strip_model_observer.h"
#include "components/download/public/common/download_item.h"
#include "components/find_in_page/find_result_observer.h"
#include "components/find_in_page/find_tab_helper.h"
#include "components/find_in_page/find_types.h"
#include "components/input/native_web_keyboard_event.h"
#include "components/password_manager/content/browser/openarc_password_hooks.h"
#include "components/permissions/permission_request.h"
#include "components/permissions/request_type.h"
#include "components/tabs/public/tab_interface.h"
#include "content/public/browser/download_item_utils.h"
#include "content/public/browser/download_manager.h"
#include "content/public/browser/navigation_controller.h"
#include "content/public/browser/navigation_handle.h"
#include "content/public/browser/render_frame_host.h"
#include "content/public/browser/web_contents.h"
#include "content/public/browser/web_contents_observer.h"
#include "openarc/tab_pages.h"
#include "third_party/blink/public/common/input/web_input_event.h"
#include "third_party/blink/public/mojom/favicon/favicon_url.mojom.h"
#include "ui/aura/window.h"
#include "ui/aura/window_tree_host.h"
#include "ui/base/page_transition_types.h"
#include "ui/views/controls/webview/openarc_hosted_page.h"
#include "ui/views/controls/webview/webview.h"
#include "ui/views/view.h"
#include "ui/views/widget/desktop_aura/desktop_native_widget_aura.h"
#include "ui/views/widget/widget.h"
#include "url/gurl.h"

#if BUILDFLAG(IS_LINUX)
#include "ui/gfx/x/connection.h"
#include "ui/gfx/x/xproto.h"
#endif
#if BUILDFLAG(IS_WIN)
#include <windows.h>
#endif

namespace openarc::embed {

namespace {

oa_chrome_events g_events = {};

// Calls one of the shell's event functions. They live in the shell's library, outside Chrome, so control-flow
// integrity's indirect-call check would stop the call.
template <typename Function, typename... Arguments>
DISABLE_CFI_ICALL void Notify(Function function, Arguments... arguments) {
  if (function) {
    function(g_events.context, arguments...);
  }
}
// A global, not a member: raw_ptr would need an exit-time destructor.
Profile* g_profile = nullptr;
oa_chrome_page_id g_next_id = 1;
bool g_quitting = false;
// While OpenArc adds a page of its own to a host's tab strip, which is no page Chrome opened.
bool g_adding_own_page = false;
void (*g_quit_done)() = nullptr;

struct ReservedKey {
  int windows_key_code;
  uint32_t modifiers;
  uint32_t id;
};

std::vector<ReservedKey>& ReservedKeys() {
  static base::NoDestructor<std::vector<ReservedKey>> keys;
  return *keys;
}

uint32_t KeyModifiers(int event_modifiers) {
  uint32_t modifiers = 0;
  if (event_modifiers & blink::WebInputEvent::kShiftKey) {
    modifiers |= OA_CHROME_KEY_SHIFT;
  }
  if (event_modifiers & blink::WebInputEvent::kControlKey) {
    modifiers |= OA_CHROME_KEY_CONTROL;
  }
  if (event_modifiers & blink::WebInputEvent::kAltKey) {
    modifiers |= OA_CHROME_KEY_ALT;
  }
  if (event_modifiers & blink::WebInputEvent::kMetaKey) {
    modifiers |= OA_CHROME_KEY_COMMAND;
  }
  return modifiers;
}

void Later(base::OnceClosure task) {
  base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(FROM_HERE, std::move(task));
}

class Page;
std::map<oa_chrome_page_id, std::unique_ptr<Page>>& Pages() {
  static base::NoDestructor<std::map<oa_chrome_page_id, std::unique_ptr<Page>>> pages;
  return *pages;
}

std::map<const content::WebContents*, Page*>& PagesByContents() {
  static base::NoDestructor<std::map<const content::WebContents*, Page*>> pages;
  return *pages;
}

Page* PageFor(const content::WebContents* contents) {
  auto it = PagesByContents().find(contents);
  return it == PagesByContents().end() ? nullptr : it->second;
}

void ReportAllClosedIfQuitting() {
  if (!g_quitting || !Pages().empty()) {
    return;
  }
  if (g_events.all_pages_closed) {
    Notify(g_events.all_pages_closed);
  }
  if (auto done = std::exchange(g_quit_done, nullptr)) {
    done();
  }
}

// The hidden Browser that holds a profile's pages as tabs, so Chrome's tab helpers attach, and what arrives in it
// that OpenArc didn't put there: a page's pop-up or a link opened in a new tab, which becomes an OpenArc page.
class PageHost : public TabStripModelObserver {
 public:
  explicit PageHost(BrowserWindowInterface* browser) : browser_(browser) {
    // Never navigated, so the blank page has no renderer process; it stays the active tab, so Chrome's window,
    // never shown, has no page of OpenArc's to show.
    std::unique_ptr<content::WebContents> blank =
        content::WebContents::Create(content::WebContents::CreateParams(browser->GetProfile()));
    placeholder_ = blank.get();
    browser->GetTabStripModel()->AppendWebContents(std::move(blank), /*foreground=*/true);
    browser->GetTabStripModel()->AddObserver(this);
  }

  BrowserWindowInterface* browser() { return browser_; }

  void Add(std::unique_ptr<content::WebContents> contents) {
    g_adding_own_page = true;
    browser_->GetTabStripModel()->AppendWebContents(std::move(contents), /*foreground=*/false);
    g_adding_own_page = false;
    // The page in use stays the active tab (an extension's popup opening over it must still see it); with none,
    // the blank one is.
    content::WebContents* active = browser_->GetTabStripModel()->GetActiveWebContents();
    if (!active || !PageFor(active)) {
      KeepPlaceholderActive();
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
    if (index != TabStripModel::kNoTab) {
      tabs->DetachAndDeleteWebContentsAt(index);
    }
  }

  void OnTabStripModelChanged(TabStripModel* model,
                              const TabStripModelChange& change,
                              const TabStripSelectionChange& selection) override {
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
  void Adopt(base::WeakPtr<content::WebContents> page, base::WeakPtr<content::WebContents> opener, bool background);

  raw_ptr<BrowserWindowInterface> browser_;
  raw_ptr<content::WebContents> placeholder_ = nullptr;
};

std::map<Profile*, PageHost*>& Hosts() {
  static base::NoDestructor<std::map<Profile*, PageHost*>> hosts;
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
  // Never shown: Chrome's window exists only to hold the tabs.
  BrowserWindowInterface* browser = CreateBrowserWindow(BrowserWindowCreateParams(*profile, false));
  if (!browser) {
    return nullptr;
  }
  if (views::Widget* widget = views::Widget::GetWidgetForNativeWindow(browser->GetWindow()->GetNativeWindow())) {
    widget->SetNativeWindowProperty(views::kOpenArcPageHostWindow, widget);
    widget->GetRootView()->SetCanProcessEventsWithinSubtree(false);
  }
  auto* host = new PageHost(browser);
  Hosts()[profile] = host;
  return host;
}

class Page : public content::WebContentsObserver, public find_in_page::FindResultObserver {
 public:
  // A page OpenArc made, or one Chrome opened that OpenArc takes (`opened`); it shows once Attach places it.
  Page(oa_chrome_page_id id, content::WebContents* contents) : id_(id), contents_(contents) {
    contents_->SetUserData(views::OpenArcHostedPageKey(), std::make_unique<base::SupportsUserData::Data>());
    PagesByContents()[contents_] = this;
    Observe(contents_);
    if (auto* find = find_in_page::FindTabHelper::FromWebContents(contents_)) {
      find_observation_.Observe(find);
    }
  }

  ~Page() override {
    find_observation_.Reset();
    Observe(nullptr);
    if (web_view_) {
      web_view_->SetWebContents(nullptr);
    }
    widget_.reset();
    if (contents_) {
      PagesByContents().erase(contents_);
      if (PageHost* host = HostOf(contents_)) {
        host->Destroy(contents_);
      }
    }
  }

  oa_chrome_page_id id() const { return id_; }
  content::WebContents* contents() const { return contents_; }

  // Shows the page in a views widget that is a child window of `parent`.
  void Attach(gfx::AcceleratedWidget parent, const gfx::Size& size, bool hidden) {
    if (widget_ || !contents_) {
      return;
    }
    widget_ = std::make_unique<views::Widget>();
    views::Widget::InitParams params(views::Widget::InitParams::CLIENT_OWNS_WIDGET,
                                     views::Widget::InitParams::TYPE_CONTROL);
    params.parent_widget = parent;
    params.child = true;
    params.native_widget = new views::DesktopNativeWidgetAura(widget_.get());
    params.bounds = gfx::Rect(size);
    params.opacity = views::Widget::InitParams::WindowOpacity::kOpaque;
    params.remove_standard_frame = true;
    params.activatable = views::Widget::InitParams::Activatable::kYes;
    widget_->Init(std::move(params));
    // This widget's WebView attaches the page, which every other WebView leaves alone.
    widget_->SetNativeWindowProperty(views::kOpenArcPageHolderWindow, widget_.get());
    auto web_view = std::make_unique<views::WebView>(Profile::FromBrowserContext(contents_->GetBrowserContext()));
    web_view->SetWebContents(contents_);
    web_view_ = widget_->SetContentsView(std::move(web_view));
    SetHidden(hidden);
  }

  void Load(const std::string& url) {
    content::NavigationController::LoadURLParams params((GURL(url)));
    params.transition_type = ui::PAGE_TRANSITION_TYPED;
    contents_->GetController().LoadURLWithParams(params);
  }

  void Command(int command) {
    auto& controller = contents_->GetController();
    switch (command) {
      case OA_CHROME_PAGE_BACK:
        if (controller.CanGoBack()) {
          controller.GoBack();
        }
        break;
      case OA_CHROME_PAGE_FORWARD:
        if (controller.CanGoForward()) {
          controller.GoForward();
        }
        break;
      case OA_CHROME_PAGE_RELOAD:
        controller.Reload(content::ReloadType::NORMAL, true);
        break;
      case OA_CHROME_PAGE_STOP:
        contents_->Stop();
        break;
    }
  }

  void SetHidden(bool hidden) {
    if (!widget_) {
      return;
    }
    if (hidden) {
      widget_->Hide();
      contents_->WasHidden();
    } else {
      widget_->Show();
      contents_->WasShown();
      BecomeActiveTab();
    }
  }

  // Chrome's active tab follows the page in use, as on macOS: its permission prompts show only for the active tab,
  // and extensions see the tab the user is on.
  void BecomeActiveTab() {
    PageHost* host = contents_ ? HostOf(contents_) : nullptr;
    // An extension's popup the shell shows stays out of it, so the popup sees the page it was opened over.
    if (!host || contents_->GetVisibleURL().SchemeIs("chrome-extension")) {
      return;
    }
    TabStripModel* tabs = host->browser()->GetTabStripModel();
    int index = tabs->GetIndexOfWebContents(contents_);
    if (index != TabStripModel::kNoTab && tabs->active_index() != index) {
      tabs->ActivateTabAt(index);
    }
  }

  void SetFocus(bool focus) {
    if (!focus || !widget_) {
      return;
    }
    gfx::AcceleratedWidget window = widget_->GetNativeWindow()->GetHost()->GetAcceleratedWidget();
#if BUILDFLAG(IS_LINUX)
    x11::Connection::Get()->SetInputFocus(x11::InputFocus::Parent, static_cast<x11::Window>(window),
                                          x11::Time::CurrentTime);
#elif BUILDFLAG(IS_WIN)
    ::SetFocus(window);
#endif
    contents_->Focus();
  }

  void SetBounds(int width, int height) {
    if (!widget_) {
      return;
    }
    // Device pixels to the widget's DIPs; the widget is a child window at its parent's origin.
    float scale = widget_->GetNativeWindow()->GetHost()->device_scale_factor();
    if (scale <= 0) {
      scale = 1;
    }
    widget_->SetBounds(gfx::Rect(0, 0, static_cast<int>(width / scale), static_cast<int>(height / scale)));
  }

  void Find(const std::string& text, bool forward, bool find_next) {
    auto* find = find_in_page::FindTabHelper::FromWebContents(contents_);
    if (!find) {
      return;
    }
    if (!find_next) {
      find->StopFinding(find_in_page::SelectionAction::kKeep);
    }
    find->StartFinding(base::UTF8ToUTF16(text), forward, /*case_sensitive=*/false, /*find_match=*/true);
  }

  void StopFinding() {
    if (auto* find = find_in_page::FindTabHelper::FromWebContents(contents_)) {
      find->StopFinding(find_in_page::SelectionAction::kKeep);
    }
  }

  void SetMuted(bool muted) {
    SetTabAudioMuted(contents_, muted, TabMutedReason::kAudioIndicator, std::string());
  }

  // Keys in the page: one the shell keeps goes to it, every other to the page; Chrome's own shortcuts never run.
  int HandleKey(const input::NativeWebKeyboardEvent& event, bool unhandled) {
    if (unhandled || (event.GetType() != blink::WebInputEvent::Type::kRawKeyDown &&
                      event.GetType() != blink::WebInputEvent::Type::kKeyUp)) {
      return 0;
    }
    const uint32_t modifiers = KeyModifiers(event.GetModifiers());
    for (const ReservedKey& key : ReservedKeys()) {
      if (key.windows_key_code == event.windows_key_code && key.modifiers == modifiers) {
        if (event.GetType() == blink::WebInputEvent::Type::kRawKeyDown) {
          Notify(g_events.reserved_key, id_, key.id);
        }
        return 1;
      }
    }
    return 0;
  }

  // content::WebContentsObserver
  void DidFinishNavigation(content::NavigationHandle* navigation) override {
    if (navigation->IsInPrimaryMainFrame() && navigation->HasCommitted()) {
      Notify(g_events.address_changed, id_, contents_->GetLastCommittedURL().spec().c_str());
    }
  }
  void TitleWasSet(content::NavigationEntry*) override {
    Notify(g_events.title_changed, id_, base::UTF16ToUTF8(contents_->GetTitle()).c_str());
  }
  void DidUpdateFaviconURL(content::RenderFrameHost*,
                           const std::vector<blink::mojom::FaviconURLPtr>& candidates,
                           blink::mojom::FaviconUpdateReason) override {
    const std::string url = candidates.empty() ? std::string() : candidates.front()->icon_url.spec();
    Notify(g_events.favicon_changed, id_, url.c_str());
  }
  void DidStartLoading() override { ReportLoading(true); }
  void DidStopLoading() override { ReportLoading(false); }
  void OnWebContentsFocused(content::RenderWidgetHost*) override {
    BecomeActiveTab();
    Notify(g_events.page_focused, id_);
  }
  void OnAudioStateChanged(bool audible) override { Notify(g_events.audible_changed, id_, audible); }
  void WebContentsDestroyed() override {
    // Chrome closed the page itself (window.close()): the shell's tab goes.
    PagesByContents().erase(contents_);
    contents_ = nullptr;
    Observe(nullptr);
    Later(base::BindOnce(&Page::Forget, id_));
  }

  // find_in_page::FindResultObserver
  void OnFindResultAvailable(content::WebContents* contents) override {
    auto* find = find_in_page::FindTabHelper::FromWebContents(contents);
    if (!find) {
      return;
    }
    const find_in_page::FindNotificationDetails& details = find->find_result();
    Notify(g_events.find_result, id_, static_cast<int64_t>(details.number_of_matches()),
           static_cast<int64_t>(details.active_match_ordinal()), details.final_update());
  }
  void OnFindTabHelperDestroyed(find_in_page::FindTabHelper* helper) override { find_observation_.Reset(); }

 private:
  static void Forget(oa_chrome_page_id id) {
    auto it = Pages().find(id);
    if (it == Pages().end()) {
      return;
    }
    Pages().erase(it);
    Notify(g_events.page_closed, id);
    ReportAllClosedIfQuitting();
  }

  void ReportLoading(bool loading) {
    auto& controller = contents_->GetController();
    Notify(g_events.loading_changed, id_, loading, controller.CanGoBack(), controller.CanGoForward());
  }

  const oa_chrome_page_id id_;
  raw_ptr<content::WebContents> contents_;
  std::unique_ptr<views::Widget> widget_;
  raw_ptr<views::WebView> web_view_ = nullptr;
  base::ScopedObservation<find_in_page::FindTabHelper, find_in_page::FindResultObserver> find_observation_{this};
};

void PageHost::Adopt(base::WeakPtr<content::WebContents> page,
                     base::WeakPtr<content::WebContents> opener,
                     bool background) {
  if (!page || !browser_) {
    return;
  }
  if (!background) {
    KeepPlaceholderActive();
  }
  Page* from = opener ? PageFor(opener.get()) : nullptr;
  if (!from) {
    // A page with no opener of OpenArc's (an extension's tab): it opens beside the latest page of its profile.
    for (auto it = Pages().rbegin(); it != Pages().rend() && !from; ++it) {
      if (it->second->contents() && it->second->contents()->GetBrowserContext() == page->GetBrowserContext()) {
        from = it->second.get();
      }
    }
  }
  if (!from || g_quitting || !g_events.page_opened) {
    Destroy(page.get());
    return;
  }
  const oa_chrome_page_id id = g_next_id++;
  Pages()[id] = std::make_unique<Page>(id, page.get());
  Notify(g_events.page_opened, from->id(), id, page->GetVisibleURL().spec().c_str(), !background);
}

// Chrome's permission prompts for OpenArc's pages, which the shell shows (permission_requested): Allow, Block or no
// answer, and Chrome remembers the site's answer. As permission_prompt.mm does on macOS.
std::string_view PermissionKind(permissions::RequestType type) {
  using permissions::RequestType;
  switch (type) {
    case RequestType::kCameraStream:
    case RequestType::kCameraPanTiltZoom:
      return "camera";
    case RequestType::kMicStream:
      return "microphone";
    case RequestType::kGeolocation:
      return "location";
    case RequestType::kNotifications:
      return "notifications";
    case RequestType::kClipboard:
      return "clipboard";
    case RequestType::kMidiSysex:
      return "midi";
    case RequestType::kWindowManagement:
      return "windowManagement";
    case RequestType::kLocalFonts:
      return "localFonts";
    case RequestType::kIdleDetection:
      return "idleDetection";
    case RequestType::kStorageAccess:
    case RequestType::kTopLevelStorageAccess:
      return "storageAccess";
    case RequestType::kMultipleDownloads:
      return "multipleDownloads";
    default:
      return "other";
  }
}

// The requests' kinds, comma-separated, in the order the prompt lists them.
std::string PermissionKinds(const permissions::PermissionPrompt::Delegate& delegate) {
  constexpr std::string_view kOrder[] = {
      "camera",     "microphone",    "location",      "notifications",     "clipboard", "midi", "windowManagement",
      "localFonts", "idleDetection", "storageAccess", "multipleDownloads", "other",
  };
  std::string kinds;
  for (std::string_view kind : kOrder) {
    if (std::ranges::any_of(delegate.Requests(),
                            [kind](const auto& request) { return PermissionKind(request->request_type()) == kind; })) {
      if (!kinds.empty()) {
        kinds += ',';
      }
      kinds += kind;
    }
  }
  return kinds;
}

class ShellPermissionPrompt;
uint64_t g_next_prompt_id = 0;

std::map<uint64_t, base::WeakPtr<ShellPermissionPrompt>>& Prompts() {
  static base::NoDestructor<std::map<uint64_t, base::WeakPtr<ShellPermissionPrompt>>> prompts;
  return *prompts;
}

class ShellPermissionPrompt : public permissions::PermissionPrompt {
 public:
  ShellPermissionPrompt(oa_chrome_page_id page, Delegate* delegate)
      : page_(page), delegate_(delegate), id_(++g_next_prompt_id) {}
  ShellPermissionPrompt(const ShellPermissionPrompt&) = delete;
  ShellPermissionPrompt& operator=(const ShellPermissionPrompt&) = delete;

  // Chrome is done with the requests: answered, or withdrawn by a navigation, the page closing or a request ahead
  // of them, which closes the shell's prompt.
  ~ShellPermissionPrompt() override {
    Prompts().erase(id_);
    if (shown_ && !answered_) {
      Notify(g_events.permission_withdrawn, page_, id_);
    }
  }

  // Asks the shell. False leaves the requests to Chrome.
  bool Show() {
    const std::string kinds = PermissionKinds(*delegate_);
    if (!g_events.permission_requested || kinds.empty()) {
      return false;
    }
    shown_ = true;
    Prompts()[id_] = weak_factory_.GetWeakPtr();
    Notify(g_events.permission_requested, page_, id_, delegate_->GetRequestingOrigin().spec().c_str(), kinds.c_str());
    return true;
  }

  // 1 allows, 0 blocks, -1 closes without an answer. Chrome may destroy the prompt inside the call, so nothing
  // here touches it after.
  void Answer(int answer) {
    if (answered_) {
      return;
    }
    answered_ = true;
    const PromptOptions options(std::monostate{});
    if (answer == 1) {
      delegate_->Accept(options);
    } else if (answer == 0) {
      delegate_->Deny(options);
    } else {
      delegate_->Dismiss(options);
    }
  }

  // permissions::PermissionPrompt:
  bool UpdateAnchor() override { return true; }
  TabSwitchingBehavior GetTabSwitchingBehavior() override { return TabSwitchingBehavior::kKeepPromptAlive; }
  permissions::PermissionPromptDisposition GetPromptDisposition() const override {
    return permissions::PermissionPromptDisposition::CUSTOM_MODAL_DIALOG;
  }
  bool IsAskPrompt() const override { return true; }
  std::optional<gfx::Rect> GetViewBoundsInScreen() const override { return std::nullopt; }
  std::vector<permissions::ElementAnchoredBubbleVariant> GetPromptVariants() const override { return {}; }
  std::optional<permissions::feature_params::PermissionElementPromptPosition> GetPromptPosition() const override {
    return std::nullopt;
  }

 private:
  const oa_chrome_page_id page_;
  // The PermissionRequestManager, which owns this prompt.
  const raw_ptr<Delegate> delegate_;
  const uint64_t id_;
  bool shown_ = false;
  bool answered_ = false;
  base::WeakPtrFactory<ShellPermissionPrompt> weak_factory_{this};
};

std::unique_ptr<permissions::PermissionPrompt> PagePermissionPrompt(content::WebContents* contents,
                                                                    permissions::PermissionPrompt::Delegate* delegate) {
  Page* page = PageFor(contents);
  if (!page) {
    return nullptr;
  }
  auto prompt = std::make_unique<ShellPermissionPrompt>(page->id(), delegate);
  if (!prompt->Show()) {
    return nullptr;
  }
  return prompt;
}

// A sign-in Chrome's password manager would ask to save: the shell asks and keeps it, so Chrome neither shows its
// prompt nor saves (patches/password-prompts.patch). As chrome_page.mm does on macOS.
bool PasswordSubmitted(content::WebContents* contents,
                       const GURL& url,
                       const std::u16string& username,
                       const std::u16string& password) {
  Page* page = PageFor(contents);
  if (!page || !g_events.password_submitted) {
    return false;
  }
  Notify(g_events.password_submitted, page->id(), url.spec().c_str(), base::UTF16ToUTF8(username).c_str(),
         base::UTF16ToUTF8(password).c_str());
  return true;
}

// The frame a password form was announced from, as the shell names it: the frame's process and routing ids.
std::string FrameName(content::RenderFrameHost* frame) {
  content::GlobalRenderFrameHostId id = frame->GetGlobalId();
  return base::NumberToString(id.child_id.value()) + ":" + base::NumberToString(id.frame_routing_id);
}

content::RenderFrameHost* FrameNamed(std::string_view name) {
  const size_t colon = name.find(':');
  int child = 0;
  int routing = 0;
  if (colon == std::string_view::npos || !base::StringToInt(name.substr(0, colon), &child) ||
      !base::StringToInt(name.substr(colon + 1), &routing)) {
    return nullptr;
  }
  return content::RenderFrameHost::FromID(child, routing);
}

// A frame of one of OpenArc's pages has a password form: the shell offers its saved sign-ins once per document.
void PasswordFormFound(content::RenderFrameHost* frame) {
  content::WebContents* contents = content::WebContents::FromRenderFrameHost(frame);
  Page* page = contents ? PageFor(contents) : nullptr;
  if (!page || !g_events.password_form_found) {
    return;
  }
  // Chrome parses a document's forms again as they change; the frame token and address name the document.
  static base::NoDestructor<std::set<std::string>> announced;
  const std::string key = frame->GetFrameToken().ToString() + " " + frame->GetLastCommittedURL().spec();
  if (!announced->insert(key).second) {
    return;
  }
  if (announced->size() > 1000) {
    announced->clear();
    announced->insert(key);
  }
  Notify(g_events.password_form_found, page->id(), FrameName(frame).c_str(),
         frame->GetLastCommittedURL().spec().c_str());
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

// The profile's downloads, reported to the shell as they start and change (download_updated), with the page that
// started each. As chrome_page.mm's watch does on macOS.
class DownloadsWatch : public content::DownloadManager::Observer, public download::DownloadItem::Observer {
 public:
  void Watch(Profile* profile) {
    content::DownloadManager* manager = profile->GetDownloadManager();
    if (!manager || managers_.count(manager)) {
      return;
    }
    managers_.insert(manager);
    manager->AddObserver(this);
    ApplyDirectory(manager);
  }

  // The shell's download folder (Settings ▸ Downloads): Chrome's own download and Save Page folders follow it in
  // every profile.
  void SetDirectory(const base::FilePath& directory) {
    directory_ = directory;
    for (content::DownloadManager* manager : managers_) {
      ApplyDirectory(manager);
    }
  }

  void Cancel(uint32_t identifier) {
    for (content::DownloadManager* manager : managers_) {
      if (download::DownloadItem* item = manager->GetDownload(identifier)) {
        item->Cancel(/*user_cancel=*/true);
        return;
      }
    }
  }

  // content::DownloadManager::Observer:
  void OnDownloadCreated(content::DownloadManager* manager, download::DownloadItem* item) override {
    // Chrome makes an item for every download in the profile's history as it starts; only new ones are news.
    if (item->GetState() != download::DownloadItem::IN_PROGRESS) {
      return;
    }
    item->AddObserver(this);
    Report(item);
  }
  void ManagerGoingDown(content::DownloadManager* manager) override {
    manager->RemoveObserver(this);
    managers_.erase(manager);
  }

  // download::DownloadItem::Observer:
  void OnDownloadUpdated(download::DownloadItem* item) override {
    Report(item);
    if (item->IsDone()) {
      item->RemoveObserver(this);
    }
  }
  void OnDownloadDestroyed(download::DownloadItem* item) override { item->RemoveObserver(this); }

 private:
  void Report(download::DownloadItem* item);

  void ApplyDirectory(content::DownloadManager* manager) {
    DownloadPrefs* prefs = directory_.empty() ? nullptr : DownloadPrefs::FromDownloadManager(manager);
    if (!prefs) {
      return;
    }
    if (prefs->DownloadPath() != directory_) {
      prefs->SetDownloadPath(directory_);
    }
    if (prefs->SaveFilePath() != directory_) {
      prefs->SetSaveFilePath(directory_);
    }
  }

  std::set<raw_ptr<content::DownloadManager>> managers_;
  base::FilePath directory_;
};

DownloadsWatch& Downloads() {
  static base::NoDestructor<DownloadsWatch> watch;
  return *watch;
}

void DownloadsWatch::Report(download::DownloadItem* item) {
  if (!g_events.download_updated) {
    return;
  }
  Page* page = PageFor(content::DownloadItemUtils::GetWebContents(item));
  int state = OA_CHROME_DOWNLOAD_IN_PROGRESS;
  switch (item->GetState()) {
    case download::DownloadItem::COMPLETE:
      state = OA_CHROME_DOWNLOAD_COMPLETE;
      break;
    case download::DownloadItem::CANCELLED:
      state = OA_CHROME_DOWNLOAD_CANCELED;
      break;
    case download::DownloadItem::INTERRUPTED:
      state = OA_CHROME_DOWNLOAD_INTERRUPTED;
      break;
    default:
      break;
  }
  Notify(g_events.download_updated, page ? page->id() : oa_chrome_page_id{0}, item->GetId(),
         item->GetFileNameToReportUser().AsUTF8Unsafe().c_str(), item->GetURL().spec().c_str(),
         item->GetTargetFilePath().AsUTF8Unsafe().c_str(), item->GetReceivedBytes(), item->GetTotalBytes(),
         item->CurrentSpeed(), state);
}

Page* Find(oa_chrome_page_id page) {
  auto it = Pages().find(page);
  return it == Pages().end() ? nullptr : it->second.get();
}

gfx::AcceleratedWidget ParentWidget(uint64_t parent) {
#if BUILDFLAG(IS_WIN)
  return reinterpret_cast<HWND>(static_cast<uintptr_t>(parent));
#else
  return static_cast<gfx::AcceleratedWidget>(parent);
#endif
}

// Chrome's hooks for OpenArc's pages (chrome/browser/openarc_engine_hooks.h).
int KeyEvent(content::WebContents* contents, const input::NativeWebKeyboardEvent& event, bool unhandled) {
  Page* page = PageFor(contents);
  return page ? page->HandleKey(event, unhandled) : -1;
}

// Element fullscreen stays in the page: Chrome's window, never shown, is not made fullscreen for it.
bool PageFullscreen(content::WebContents* contents, bool enter) {
  return PageFor(contents) != nullptr;
}

int PageIsFullscreen(const content::WebContents* contents) {
  return PageFor(contents) ? 0 : -1;
}

// The shell shows no link under the pointer yet; Chrome's window, never shown, has nowhere to show it.
bool TargetURL(content::WebContents* contents, const GURL& url) {
  return PageFor(contents) != nullptr;
}

void NavigationThrottles(content::NavigationThrottleRegistry& registry) {
  content::NavigationHandle& handle = registry.GetNavigationHandle();
  if (handle.IsInPrimaryMainFrame() && PageFor(handle.GetWebContents())) {
    registry.AddThrottle(CreateTabPageThrottle(registry));
  }
}

}  // namespace

void SetProfile(Profile* profile) {
  g_profile = profile;
  g_key_event = &KeyEvent;
  g_page_fullscreen = &PageFullscreen;
  g_page_is_fullscreen = &PageIsFullscreen;
  g_target_url = &TargetURL;
  g_navigation_throttles = &NavigationThrottles;
  g_permission_prompt = &PagePermissionPrompt;
  g_password_submitted = &PasswordSubmitted;
  g_password_form_found = &PasswordFormFound;
  Downloads().Watch(profile);
}

Profile* PagesProfile() {
  return g_profile;
}

content::WebContents* PageInUse(Profile* profile) {
  auto it = Hosts().find(profile);
  if (it == Hosts().end() || !it->second->browser()) {
    return nullptr;
  }
  content::WebContents* active = it->second->browser()->GetTabStripModel()->GetActiveWebContents();
  return active && PageFor(active) ? active : nullptr;
}

void CancelDownload(uint32_t download) {
  Downloads().Cancel(download);
}

void SetDownloadDirectory(const char* path) {
  Downloads().SetDirectory(path && *path ? base::FilePath::FromUTF8Unsafe(path) : base::FilePath());
}

void FillPassword(oa_chrome_page_id page,
                  const char* frame_name,
                  const char* url_prefix,
                  const char* username,
                  const char* password) {
  Page* found = Find(page);
  content::WebContents* contents = found ? found->contents() : nullptr;
  if (!contents || !url_prefix || !username || !password) {
    return;
  }
  content::RenderFrameHost* frame =
      frame_name && *frame_name ? FrameNamed(frame_name) : contents->GetPrimaryMainFrame();
  if (!frame || content::WebContents::FromRenderFrameHost(frame) != contents) {
    return;
  }
  // The frame may have gone somewhere else since the question: it gets nothing then.
  const std::string url = frame->GetLastCommittedURL().spec();
  const std::string prefix = url_prefix;
  if (prefix.empty() || url.rfind(prefix, 0) != 0 ||
      (url.size() > prefix.size() && url[prefix.size()] != '/' && url[prefix.size()] != ':')) {
    return;
  }
  base::ListValue arguments;
  arguments.Append(username);
  arguments.Append(password);
  std::optional<std::string> json = base::WriteJson(arguments);
  if (!json) {
    return;
  }
  // The JSON array's brackets become the call's parentheses.
  const std::string call = std::string(kPasswordFillScript) + "(" + json->substr(1, json->size() - 2) + ")";
  frame->ExecuteJavaScriptInIsolatedWorld(base::UTF8ToUTF16(call), base::NullCallback(),
                                          ISOLATED_WORLD_ID_CHROME_INTERNAL);
}

void AnswerPermission(uint64_t prompt, int answer) {
  auto it = Prompts().find(prompt);
  if (it == Prompts().end() || !it->second) {
    return;
  }
  // In a task of its own: an answer from inside Chrome's call to make the prompt would find the request manager
  // mid-change.
  base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
      FROM_HERE, base::BindOnce(&ShellPermissionPrompt::Answer, it->second, answer));
}

void SetEvents(const oa_chrome_events* events) {
  g_events = events ? *events : oa_chrome_events{};
}

void ReserveKey(int windows_key_code, uint32_t modifiers, uint32_t id) {
  ReservedKeys().push_back({windows_key_code, modifiers, id});
}

oa_chrome_page_id CreatePage(uint64_t parent, int width, int height, const char* url, bool hidden) {
  if (!g_profile || g_quitting || !parent) {
    return 0;
  }
  PageHost* host = HostFor(g_profile);
  if (!host) {
    return 0;
  }
  // The page starts hidden and counts as shown once its widget shows: Chromium otherwise counts a page as on
  // screen until it has been shown once.
  content::WebContents::CreateParams params(g_profile);
  params.initially_hidden = true;
  std::unique_ptr<content::WebContents> made = content::WebContents::Create(params);
  content::WebContents* contents = made.get();
  host->Add(std::move(made));
  const oa_chrome_page_id id = g_next_id++;
  auto page = std::make_unique<Page>(id, contents);
  Page* raw = page.get();
  Pages()[id] = std::move(page);
  // Loading first gives the page its address before it shows, which keeps an extension's popup from becoming the
  // active tab.
  if (url && *url) {
    raw->Load(url);
  }
  raw->Attach(ParentWidget(parent), gfx::Size(width, height), hidden);
  // Reported once the shell's call returned, as CEF reports a page it made.
  Later(base::BindOnce(
      [](oa_chrome_page_id id) {
        if (Find(id)) {
          Notify(g_events.page_created, id);
        }
      },
      id));
  return id;
}

bool AttachPage(oa_chrome_page_id page, uint64_t parent, int width, int height, bool hidden) {
  Page* found = Find(page);
  if (!found || !parent) {
    return false;
  }
  found->Attach(ParentWidget(parent), gfx::Size(width, height), hidden);
  return true;
}

void LoadPage(oa_chrome_page_id page, const char* url) {
  if (Page* found = Find(page); found && url) {
    found->Load(url);
  }
}

void CommandPage(oa_chrome_page_id page, int command) {
  if (Page* found = Find(page)) {
    found->Command(command);
  }
}

void SetPageHidden(oa_chrome_page_id page, bool hidden) {
  if (Page* found = Find(page)) {
    found->SetHidden(hidden);
  }
}

void SetPageFocus(oa_chrome_page_id page, bool focus) {
  if (Page* found = Find(page)) {
    found->SetFocus(focus);
  }
}

void SetPageBounds(oa_chrome_page_id page, int, int, int width, int height) {
  if (Page* found = Find(page)) {
    found->SetBounds(width, height);
  }
}

void FindInPage(oa_chrome_page_id page, const char* text, bool forward, bool find_next) {
  if (Page* found = Find(page)) {
    found->Find(text ? text : "", forward, find_next);
  }
}

void StopFindingInPage(oa_chrome_page_id page) {
  if (Page* found = Find(page)) {
    found->StopFinding();
  }
}

void SetPageMuted(oa_chrome_page_id page, bool muted) {
  if (Page* found = Find(page)) {
    found->SetMuted(muted);
  }
}

void ClosePage(oa_chrome_page_id page) {
  auto it = Pages().find(page);
  if (it == Pages().end()) {
    return;
  }
  // Destroyed after the call that asked, never inside one of the page's own callbacks.
  std::unique_ptr<Page> closing = std::move(it->second);
  Pages().erase(it);
  Later(base::BindOnce(
      [](std::unique_ptr<Page> closing, oa_chrome_page_id page) {
        closing.reset();
        Notify(g_events.page_closed, page);
        ReportAllClosedIfQuitting();
      },
      std::move(closing), page));
}

void CloseAllPages(void (*done)()) {
  g_quitting = true;
  g_quit_done = done;
  std::vector<oa_chrome_page_id> pages;
  for (const auto& [id, page] : Pages()) {
    pages.push_back(id);
  }
  if (pages.empty()) {
    Later(base::BindOnce(&ReportAllClosedIfQuitting));
    return;
  }
  for (oa_chrome_page_id page : pages) {
    ClosePage(page);
  }
}

}  // namespace openarc::embed
