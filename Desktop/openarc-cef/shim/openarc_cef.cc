// CEF pages for the GPUI shell: the browser process's app and one client per page. The platform
// parts (loading the library, page windows) are in openarc_cef_mac.mm, _win.cc and _linux.cc.

#include "openarc_cef.h"

#include <map>
#include <string>
#include <utility>
#include <vector>

#include "Shared/BrowserSchemes.h"
#include "include/cef_app.h"
#include "include/cef_browser.h"
#include "include/cef_client.h"
#include "include/cef_cookie.h"
#include "include/cef_request_context.h"
#include "include/cef_task.h"
#include "include/wrapper/cef_helpers.h"
#include "openarc_cef_platform.h"

namespace openarc_cef {

namespace {

oa_cef_callbacks g_callbacks = {};
bool g_quitting = false;
oa_page_id g_next_page = 1;

class PageClient;
/// Whether a clicked link goes to Peek instead of its pinned tab's page; the shell opens the card itself.
bool (*g_peeks_link)(void* context, oa_page_id page, const char* from, const char* url);
void* g_peeks_link_context;
std::map<oa_page_id, CefRefPtr<PageClient>>& Pages() {
  static auto* pages = new std::map<oa_page_id, CefRefPtr<PageClient>>();
  return *pages;
}

void QuitWhenNoPages() {
  if (!g_quitting || !Pages().empty()) {
    return;
  }
  if (g_callbacks.all_pages_closed) {
    g_callbacks.all_pages_closed(g_callbacks.context);
  }
  CefQuitMessageLoop();
}

struct ReservedKey {
  int windows_key_code;
  uint32_t modifiers;
  uint32_t id;
};

std::vector<ReservedKey>& ReservedKeys() {
  static std::vector<ReservedKey> keys;
  return keys;
}

uint32_t KeyModifiers(uint32_t event_flags) {
  uint32_t modifiers = 0;
  if (event_flags & EVENTFLAG_SHIFT_DOWN) {
    modifiers |= OA_KEY_SHIFT;
  }
  if (event_flags & EVENTFLAG_CONTROL_DOWN) {
    modifiers |= OA_KEY_CONTROL;
  }
  if (event_flags & EVENTFLAG_ALT_DOWN) {
    modifiers |= OA_KEY_ALT;
  }
  if (event_flags & EVENTFLAG_COMMAND_DOWN) {
    modifiers |= OA_KEY_COMMAND;
  }
  return modifiers;
}

class PageClient : public CefClient,
                   public CefDisplayHandler,
                   public CefFocusHandler,
                   public CefKeyboardHandler,
                   public CefLifeSpanHandler,
                   public CefLoadHandler,
                   public CefRequestHandler {
 public:
  explicit PageClient(oa_page_id id) : id_(id) {}

  oa_page_id id() const { return id_; }
  CefRefPtr<CefBrowser> browser() const { return browser_; }

  /// Closes the page now, or as soon as CEF reports it, when it is still being made.
  void Close() {
    close_requested_ = true;
    if (browser_) {
      browser_->GetHost()->CloseBrowser(true);
    }
  }

  void SetHidden(bool hidden) {
    hidden_ = hidden;
    if (browser_) {
      browser_->GetHost()->WasHidden(hidden);
    }
  }

  CefRefPtr<CefDisplayHandler> GetDisplayHandler() override { return this; }
  CefRefPtr<CefFocusHandler> GetFocusHandler() override { return this; }
  CefRefPtr<CefKeyboardHandler> GetKeyboardHandler() override { return this; }
  CefRefPtr<CefLifeSpanHandler> GetLifeSpanHandler() override { return this; }
  CefRefPtr<CefRequestHandler> GetRequestHandler() override { return this; }
  CefRefPtr<CefLoadHandler> GetLoadHandler() override { return this; }

  // CefDisplayHandler
  void OnAddressChange(CefRefPtr<CefBrowser> browser,
                       CefRefPtr<CefFrame> frame,
                       const CefString& url) override {
    if (frame->IsMain() && g_callbacks.address_changed) {
      g_callbacks.address_changed(g_callbacks.context, id_, url.ToString().c_str());
    }
  }

  void OnTitleChange(CefRefPtr<CefBrowser> browser, const CefString& title) override {
    if (g_callbacks.title_changed) {
      g_callbacks.title_changed(g_callbacks.context, id_, title.ToString().c_str());
    }
  }

  void OnFaviconURLChange(CefRefPtr<CefBrowser> browser,
                          const std::vector<CefString>& icon_urls) override {
    if (g_callbacks.favicon_changed) {
      const std::string url = icon_urls.empty() ? std::string() : icon_urls.front().ToString();
      g_callbacks.favicon_changed(g_callbacks.context, id_, url.c_str());
    }
  }

  void OnFullscreenModeChange(CefRefPtr<CefBrowser> browser, bool fullscreen) override {
    if (g_callbacks.fullscreen_changed) {
      g_callbacks.fullscreen_changed(g_callbacks.context, id_, fullscreen);
    }
  }

  // CefFocusHandler
  void OnGotFocus(CefRefPtr<CefBrowser> browser) override {
    if (g_callbacks.page_focused) {
      g_callbacks.page_focused(g_callbacks.context, id_);
    }
  }

  // CefKeyboardHandler
  bool OnPreKeyEvent(CefRefPtr<CefBrowser> browser,
                     const CefKeyEvent& event,
                     CefEventHandle os_event,
                     bool* is_keyboard_shortcut) override {
    if (event.type != KEYEVENT_RAWKEYDOWN && event.type != KEYEVENT_KEYUP) {
      return false;
    }
    // Escape takes a page out of fullscreen before the page sees it, as in the Mac app.
    constexpr int kEscapeKeyCode = 0x1B;
    if (event.windows_key_code == kEscapeKeyCode && browser->GetHost()->IsFullscreen()) {
      if (event.type == KEYEVENT_RAWKEYDOWN) {
        browser->GetHost()->ExitFullscreen(true);
      }
      return true;
    }
    const uint32_t modifiers = KeyModifiers(event.modifiers);
    for (const ReservedKey& key : ReservedKeys()) {
      if (key.windows_key_code == event.windows_key_code && key.modifiers == modifiers) {
        // The key's release goes nowhere either, so the page never sees half a key press.
        if (event.type == KEYEVENT_RAWKEYDOWN && g_callbacks.reserved_key) {
          g_callbacks.reserved_key(g_callbacks.context, id_, key.id);
        }
        return true;
      }
    }
    return false;
  }

  // CefRequestHandler
  /// A pinned tab's clicked link to another site opens in Peek when Settings say so, the tab keeping its page.
  bool OnBeforeBrowse(CefRefPtr<CefBrowser> browser,
                      CefRefPtr<CefFrame> frame,
                      CefRefPtr<CefRequest> request,
                      bool user_gesture,
                      bool is_redirect) override {
    if (!g_peeks_link || !user_gesture || is_redirect || !frame->IsMain()) {
      return false;
    }
    const std::string from = frame->GetURL().ToString();
    const std::string url = request->GetURL().ToString();
    return g_peeks_link(g_peeks_link_context, id_, from.c_str(), url.c_str());
  }

  // CefLifeSpanHandler
  bool OnBeforePopup(CefRefPtr<CefBrowser> browser,
                     CefRefPtr<CefFrame> frame,
                     int popup_id,
                     const CefString& target_url,
                     const CefString& target_frame_name,
                     CefLifeSpanHandler::WindowOpenDisposition target_disposition,
                     bool user_gesture,
                     const CefPopupFeatures& popup_features,
                     CefWindowInfo& window_info,
                     CefRefPtr<CefClient>& client,
                     CefBrowserSettings& settings,
                     CefRefPtr<CefDictionaryValue>& extra_info,
                     bool* no_javascript_access) override {
    // Every new window becomes a tab of the shell; the shell makes its page.
    if (g_callbacks.open_requested) {
      const bool foreground = target_disposition != CEF_WOD_NEW_BACKGROUND_TAB;
      g_callbacks.open_requested(g_callbacks.context, id_, target_url.ToString().c_str(),
                                 foreground);
    }
    return true;
  }

  void OnAfterCreated(CefRefPtr<CefBrowser> browser) override {
    browser_ = browser;
    PlatformPageCreated(browser);
    if (hidden_) {
      browser->GetHost()->WasHidden(true);
    }
    if (g_callbacks.page_created) {
      g_callbacks.page_created(g_callbacks.context, id_);
    }
    if (close_requested_) {
      browser->GetHost()->CloseBrowser(true);
    }
  }

  bool DoClose(CefRefPtr<CefBrowser> browser) override {
    // The page is a child of the shell's window: its own view goes now. Returning false would have CEF close
    // the whole top-level window instead, which never finishes the page's close and stalls quitting.
    return PlatformRemovePageView(browser);
  }

  void OnBeforeClose(CefRefPtr<CefBrowser> browser) override {
    browser_ = nullptr;
    CefRefPtr<PageClient> keep_alive(this);
    Pages().erase(id_);
    if (g_callbacks.page_closed) {
      g_callbacks.page_closed(g_callbacks.context, id_);
    }
    QuitWhenNoPages();
  }

  // CefLoadHandler
  void OnLoadingStateChange(CefRefPtr<CefBrowser> browser,
                            bool is_loading,
                            bool can_go_back,
                            bool can_go_forward) override {
    if (g_callbacks.loading_changed) {
      g_callbacks.loading_changed(g_callbacks.context, id_, is_loading, can_go_back,
                                  can_go_forward);
    }
  }

 private:
  const oa_page_id id_;
  CefRefPtr<CefBrowser> browser_;
  bool close_requested_ = false;
  bool hidden_ = false;

  IMPLEMENT_REFCOUNTING(PageClient);
};

class BrowserProcessApp : public CefApp, public CefBrowserProcessHandler {
 public:
  CefRefPtr<CefBrowserProcessHandler> GetBrowserProcessHandler() override { return this; }

  void OnRegisterCustomSchemes(CefRawPtr<CefSchemeRegistrar> registrar) override {
    // Every process registers the same schemes; the helpers run OpenArc's own apps.
    shared::RegisterOpenArcCustomSchemes(registrar);
  }

  void OnBeforeCommandLineProcessing(const CefString& process_type,
                                     CefRefPtr<CefCommandLine> command_line) override {
    if (!process_type.empty()) {
      return;
    }
    // The shell hides a page's view itself when it leaves the screen, and tells Chromium.
    command_line->AppendSwitch("disable-backgrounding-occluded-windows");
  }

 private:
  IMPLEMENT_REFCOUNTING(BrowserProcessApp);
};

CefRefPtr<PageClient> FindPage(oa_page_id page) {
  auto it = Pages().find(page);
  return it == Pages().end() ? nullptr : it->second;
}

/// The page's history addresses, oldest first.
class NavigationURLs : public CefNavigationEntryVisitor {
 public:
  bool Visit(CefRefPtr<CefNavigationEntry> entry, bool current, int index, int total) override {
    urls.push_back(entry->GetURL().ToString());
    return true;
  }

  std::vector<std::string> urls;

 private:
  IMPLEMENT_REFCOUNTING(NavigationURLs);
};

/// A cookie as the layer hands it out, owning its strings.
struct CookieCopy {
  std::string name, value, domain, path;
  bool secure, http_only, has_expires;
  double expires;
  int same_site;
};

/// Hands the collected cookies to the shell on the UI thread.
class CookiesTask : public CefTask {
 public:
  CookiesTask(std::vector<CookieCopy> cookies, void (*done)(void*, const oa_cef_cookie*, size_t), void* context)
      : cookies_(std::move(cookies)), done_(done), context_(context) {}

  void Execute() override {
    std::vector<oa_cef_cookie> out;
    out.reserve(cookies_.size());
    for (const CookieCopy& cookie : cookies_) {
      out.push_back({cookie.name.c_str(), cookie.value.c_str(), cookie.domain.c_str(), cookie.path.c_str(),
                     cookie.secure, cookie.http_only, cookie.has_expires, cookie.expires, cookie.same_site});
    }
    done_(context_, out.data(), out.size());
  }

 private:
  std::vector<CookieCopy> cookies_;
  void (*done_)(void*, const oa_cef_cookie*, size_t);
  void* context_;
  IMPLEMENT_REFCOUNTING(CookiesTask);
};

/// Reads every cookie of a profile; the visit ends when CEF lets the visitor go, with or without cookies.
class CookieCollector : public CefCookieVisitor {
 public:
  CookieCollector(void (*done)(void*, const oa_cef_cookie*, size_t), void* context)
      : done_(done), context_(context) {}

  ~CookieCollector() override { CefPostTask(TID_UI, new CookiesTask(std::move(cookies_), done_, context_)); }

  bool Visit(const CefCookie& cookie, int count, int total, bool& delete_cookie) override {
    // Chromium's expiry counts microseconds from 1601; the shell's from 1970, in seconds.
    constexpr double kWindowsEpochOffset = 11644473600.0;
    cookies_.push_back({CefString(&cookie.name).ToString(), CefString(&cookie.value).ToString(),
                        CefString(&cookie.domain).ToString(), CefString(&cookie.path).ToString(),
                        cookie.secure != 0, cookie.httponly != 0, cookie.has_expires != 0,
                        static_cast<double>(cookie.expires.val) / 1e6 - kWindowsEpochOffset,
                        static_cast<int>(cookie.same_site)});
    return true;
  }

 private:
  std::vector<CookieCopy> cookies_;
  void (*done_)(void*, const oa_cef_cookie*, size_t);
  void* context_;
  IMPLEMENT_REFCOUNTING(CookieCollector);
};

}  // namespace

CefRefPtr<CefBrowser> BrowserForPage(oa_page_id page) {
  CefRefPtr<PageClient> client = FindPage(page);
  return client ? client->browser() : nullptr;
}

CefRefPtr<CefApp> CreateBrowserProcessApp() {
  return new BrowserProcessApp();
}

}  // namespace openarc_cef

using namespace openarc_cef;

namespace {

/// Developer Tools in a window of their own, as the Mac app's CEF pages open them; the shell docks that window
/// beside the page. Chrome-style pages (internal pages) keep none: theirs would open a Chrome window.
void ShowDevTools(CefRefPtr<CefBrowser> browser) {
  CefRefPtr<CefBrowserHost> host = browser ? browser->GetHost() : nullptr;
  if (!host || host->GetRuntimeStyle() == CEF_RUNTIME_STYLE_CHROME || host->HasDevTools()) {
    return;
  }
  CefWindowInfo window_info;
  window_info.runtime_style = CEF_RUNTIME_STYLE_ALLOY;
  host->ShowDevTools(window_info, nullptr, CefBrowserSettings(), CefPoint());
}

/// Turns on the element picker the Elements panel's own button starts.
void StartInspecting(CefRefPtr<CefBrowserHost> host) {
  host->ExecuteDevToolsMethod(0, "DOM.enable", nullptr);
  host->ExecuteDevToolsMethod(0, "Overlay.enable", nullptr);
  CefRefPtr<CefDictionaryValue> content = CefDictionaryValue::Create();
  content->SetInt("r", 111);
  content->SetInt("g", 168);
  content->SetInt("b", 220);
  content->SetDouble("a", 0.66);
  CefRefPtr<CefDictionaryValue> highlight = CefDictionaryValue::Create();
  highlight->SetBool("showInfo", true);
  highlight->SetDictionary("contentColor", content);
  CefRefPtr<CefDictionaryValue> params = CefDictionaryValue::Create();
  params->SetString("mode", "searchForNode");
  params->SetDictionary("highlightConfig", highlight);
  host->ExecuteDevToolsMethod(0, "Overlay.setInspectMode", params);
}

/// Opens the tools once the ones a panel switch closed have gone.
class DevToolsTask : public CefTask {
 public:
  explicit DevToolsTask(CefRefPtr<CefBrowser> browser) : browser_(std::move(browser)) {}
  void Execute() override { ShowDevTools(browser_); }

 private:
  CefRefPtr<CefBrowser> browser_;
  IMPLEMENT_REFCOUNTING(DevToolsTask);
};

}  // namespace

extern "C" {

bool oa_cef_initialize(int argc,
                       char** argv,
                       const oa_cef_settings* settings,
                       const oa_cef_callbacks* callbacks) {
  g_callbacks = *callbacks;

  CefSettings cef_settings;
  cef_settings.no_sandbox = PlatformNoSandbox();
  cef_settings.log_severity = LOGSEVERITY_WARNING;
  auto set = [](cef_string_t* field, const char* value) {
    if (value && *value) {
      CefString wrapped(field);
      wrapped.FromString(std::string(value));
    }
  };
  set(&cef_settings.framework_dir_path, settings->framework_dir_path);
  set(&cef_settings.main_bundle_path, settings->main_bundle_path);
  set(&cef_settings.browser_subprocess_path, settings->browser_subprocess_path);
  set(&cef_settings.root_cache_path, settings->root_cache_path);
  set(&cef_settings.cache_path, settings->cache_path);
  set(&cef_settings.locale, settings->locale);
#if !defined(__APPLE__)
  // Started without a terminal, CEF's log goes beside the profile.
  if (settings->root_cache_path && *settings->root_cache_path) {
    const std::string log_file = std::string(settings->root_cache_path) + "/cef.log";
    set(&cef_settings.log_file, log_file.c_str());
  }
#endif

  return CefInitialize(PlatformMainArgs(argc, argv), cef_settings, CreateBrowserProcessApp(),
                       PlatformSandboxInfo());
}

void oa_cef_run_message_loop(void) {
  CefRunMessageLoop();
}

void oa_cef_quit(void) {
  CEF_REQUIRE_UI_THREAD();
  g_quitting = true;
  // Closing a page erases it from the map.
  std::vector<CefRefPtr<PageClient>> pages;
  for (auto& [id, client] : Pages()) {
    pages.push_back(client);
  }
  for (auto& client : pages) {
    client->Close();
  }
  QuitWhenNoPages();
}

void oa_cef_shutdown(void) {
  Pages().clear();
  CefShutdown();
}

oa_page_id oa_cef_page_create(void* parent, int width, int height, const char* url, bool hidden) {
  CEF_REQUIRE_UI_THREAD();
  if (g_quitting) {
    return 0;
  }
  const oa_page_id id = g_next_page++;
  CefRefPtr<PageClient> client = new PageClient(id);
  client->SetHidden(hidden);

  CefWindowInfo window_info;
  window_info.SetAsChild(PlatformWindowHandle(parent),
                         CefRect(0, 0, width, height));
  window_info.runtime_style = CEF_RUNTIME_STYLE_ALLOY;
#if defined(__APPLE__)
  // Elsewhere a page starts shown in its holder, which GPUI hides while the page is off screen.
  window_info.hidden = hidden;
#endif

  CefBrowserSettings browser_settings;
  if (!CefBrowserHost::CreateBrowser(window_info, client, url ? url : "", browser_settings,
                                     nullptr, nullptr)) {
    return 0;
  }
  Pages()[id] = client;
  return id;
}

void oa_cef_page_load(oa_page_id page, const char* url) {
  if (CefRefPtr<CefBrowser> browser = BrowserForPage(page)) {
    browser->GetMainFrame()->LoadURL(url ? url : "");
  }
}

void oa_cef_page_command(oa_page_id page, oa_page_command command) {
  CefRefPtr<CefBrowser> browser = BrowserForPage(page);
  if (!browser) {
    return;
  }
  switch (command) {
    case OA_PAGE_BACK:
      browser->GoBack();
      break;
    case OA_PAGE_FORWARD:
      browser->GoForward();
      break;
    case OA_PAGE_RELOAD:
      browser->Reload();
      break;
    case OA_PAGE_STOP:
      browser->StopLoad();
      break;
  }
}

void oa_cef_page_navigation_urls(oa_page_id page, void (*add)(void* list, const char* url), void* list) {
  CefRefPtr<CefBrowser> browser = BrowserForPage(page);
  if (!browser) {
    return;
  }
  CefRefPtr<NavigationURLs> visitor = new NavigationURLs();
  browser->GetHost()->GetNavigationEntries(visitor, false);
  for (const std::string& url : visitor->urls) {
    add(list, url.c_str());
  }
}

bool oa_cef_page_cookies(oa_page_id page,
                         void (*done)(void* context, const oa_cef_cookie* cookies, size_t count),
                         void* context) {
  CefRefPtr<CefBrowser> browser = BrowserForPage(page);
  CefRefPtr<CefRequestContext> request_context = browser ? browser->GetHost()->GetRequestContext() : nullptr;
  CefRefPtr<CefCookieManager> manager = request_context ? request_context->GetCookieManager(nullptr) : nullptr;
  if (!manager) {
    return false;
  }
  // A visit CEF refuses lets the collector go at once, which still answers, with no cookies.
  manager->VisitAllCookies(new CookieCollector(done, context));
  return true;
}

void oa_cef_page_set_hidden(oa_page_id page, bool hidden) {
  if (CefRefPtr<PageClient> client = FindPage(page)) {
    client->SetHidden(hidden);
  }
}

void oa_cef_page_set_focus(oa_page_id page, bool focus) {
  if (CefRefPtr<CefBrowser> browser = BrowserForPage(page)) {
    browser->GetHost()->SetFocus(focus);
  }
}

void oa_cef_page_set_bounds(oa_page_id page, int x, int y, int width, int height) {
  if (CefRefPtr<CefBrowser> browser = BrowserForPage(page)) {
    PlatformSetPageBounds(browser, x, y, width, height);
  }
}

void oa_cef_reserve_key(int windows_key_code, uint32_t modifiers, uint32_t id) {
  ReservedKeys().push_back({windows_key_code, modifiers, id});
}

void oa_cef_page_close(oa_page_id page) {
  if (CefRefPtr<PageClient> client = FindPage(page)) {
    client->Close();
  }
}

void oa_cef_set_peeks_link(bool (*decide)(void* context, oa_page_id page, const char* from, const char* url),
                           void* context) {
  g_peeks_link = decide;
  g_peeks_link_context = context;
}

void oa_cef_page_show_devtools(oa_page_id page, const char* panel) {
  CefRefPtr<CefBrowser> browser = BrowserForPage(page);
  CefRefPtr<CefBrowserHost> host = browser ? browser->GetHost() : nullptr;
  if (!host) {
    return;
  }
  const std::string wanted = panel ? panel : "";
  if (wanted.empty()) {
    if (host->HasDevTools()) {
      host->CloseDevTools();
    } else {
      ShowDevTools(browser);
    }
    return;
  }
  if (wanted == "inspect") {
    ShowDevTools(browser);
    StartInspecting(host);
    return;
  }
  // The tools open on the panel saved in this preference, as a JSON string.
  CefRefPtr<CefRequestContext> context = host->GetRequestContext();
  const std::string saved_panel = "\"" + wanted + "\"";
  CefRefPtr<CefDictionaryValue> preferences = CefDictionaryValue::Create();
  if (context) {
    CefRefPtr<CefValue> saved = context->GetPreference("devtools.preferences");
    if (saved && saved->GetType() == VTYPE_DICTIONARY) {
      preferences = saved->GetDictionary()->Copy(false);
    }
  }
  // The command toggles its panel: open tools showing it close, tools on another panel open again on this one,
  // since the panel can't be switched from here.
  if (host->HasDevTools()) {
    const std::string shown =
        preferences->HasKey("panel-selected-tab") ? preferences->GetString("panel-selected-tab").ToString() : "";
    host->CloseDevTools();
    if (shown == saved_panel) {
      return;
    }
  }
  if (context) {
    preferences->SetString("panel-selected-tab", saved_panel);
    CefRefPtr<CefValue> value = CefValue::Create();
    value->SetDictionary(preferences);
    CefString error;
    context->SetPreference("devtools.preferences", value, error);
  }
  // A closing tools window takes a moment; the new one waits for it.
  CefPostDelayedTask(TID_UI, new DevToolsTask(browser), 300);
}

void oa_cef_page_exit_fullscreen(oa_page_id page) {
  CefRefPtr<PageClient> client = FindPage(page);
  if (client && client->browser() && client->browser()->GetHost()->IsFullscreen()) {
    client->browser()->GetHost()->ExitFullscreen(true);
  }
}

}  // extern "C"
