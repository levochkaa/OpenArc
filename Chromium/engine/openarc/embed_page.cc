// OpenArc's pages on Windows and Linux; see embed_page.h. The widget set-up follows CEF's native widget delegate
// (libcef/browser/native/native_widget_delegate.cc, BSD license).

#include "openarc/embed_page.h"

#include <map>
#include <memory>
#include <string>
#include <utility>
#include <vector>

#include "base/functional/bind.h"
#include "base/memory/raw_ptr.h"
#include "base/compiler_specific.h"
#include "base/no_destructor.h"
#include "base/strings/utf_string_conversions.h"
#include "base/task/single_thread_task_runner.h"
#include "build/build_config.h"
#include "chrome/browser/profiles/profile.h"
#include "content/public/browser/keyboard_event_processing_result.h"
#include "content/public/browser/navigation_controller.h"
#include "content/public/browser/navigation_handle.h"
#include "content/public/browser/web_contents.h"
#include "content/public/browser/web_contents_delegate.h"
#include "content/public/browser/web_contents_observer.h"
#include "components/input/native_web_keyboard_event.h"
#include "third_party/blink/public/common/input/web_input_event.h"
#include "third_party/blink/public/mojom/favicon/favicon_url.mojom.h"
#include "ui/aura/window.h"
#include "ui/aura/window_tree_host.h"
#include "ui/base/page_transition_types.h"
#include "ui/views/controls/webview/webview.h"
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

class Page;
std::map<oa_chrome_page_id, std::unique_ptr<Page>>& Pages() {
  static base::NoDestructor<std::map<oa_chrome_page_id, std::unique_ptr<Page>>> pages;
  return *pages;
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

class Page : public content::WebContentsObserver, public content::WebContentsDelegate {
 public:
  Page(oa_chrome_page_id id, gfx::AcceleratedWidget parent, const gfx::Size& size, bool hidden)
      : id_(id) {
    contents_ = content::WebContents::Create(content::WebContents::CreateParams(g_profile));
    contents_->SetDelegate(this);
    Observe(contents_.get());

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
    auto web_view = std::make_unique<views::WebView>(g_profile);
    web_view->SetWebContents(contents_.get());
    web_view_ = widget_->SetContentsView(std::move(web_view));
    SetHidden(hidden);
  }

  ~Page() override {
    Observe(nullptr);
    if (contents_) {
      contents_->SetDelegate(nullptr);
    }
    if (web_view_) {
      web_view_->SetWebContents(nullptr);
    }
    widget_.reset();
    contents_.reset();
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
    if (hidden) {
      widget_->Hide();
      contents_->WasHidden();
    } else {
      widget_->Show();
      contents_->WasShown();
    }
  }

  void SetFocus(bool focus) {
    if (!focus) {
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
    // Device pixels to the widget's DIPs; the widget is a child window at its parent's origin.
    float scale = widget_->GetNativeWindow()->GetHost()->device_scale_factor();
    if (scale <= 0) {
      scale = 1;
    }
    widget_->SetBounds(gfx::Rect(0, 0, static_cast<int>(width / scale), static_cast<int>(height / scale)));
  }

  // content::WebContentsObserver
  void DidFinishNavigation(content::NavigationHandle* navigation) override {
    if (navigation->IsInPrimaryMainFrame() && navigation->HasCommitted() && g_events.address_changed) {
      Notify(g_events.address_changed, id_, contents_->GetLastCommittedURL().spec().c_str());
    }
  }
  void TitleWasSet(content::NavigationEntry*) override {
    if (g_events.title_changed) {
      Notify(g_events.title_changed, id_, base::UTF16ToUTF8(contents_->GetTitle()).c_str());
    }
  }
  void DidUpdateFaviconURL(content::RenderFrameHost*,
                           const std::vector<blink::mojom::FaviconURLPtr>& candidates,
                           blink::mojom::FaviconUpdateReason) override {
    if (g_events.favicon_changed) {
      const std::string url = candidates.empty() ? std::string() : candidates.front()->icon_url.spec();
      Notify(g_events.favicon_changed, id_, url.c_str());
    }
  }
  void DidStartLoading() override { ReportLoading(true); }
  void DidStopLoading() override { ReportLoading(false); }
  void OnWebContentsFocused(content::RenderWidgetHost*) override {
    if (g_events.page_focused) {
      Notify(g_events.page_focused, id_);
    }
  }

  // content::WebContentsDelegate
  content::WebContents* OpenURLFromTab(
      content::WebContents* source,
      const content::OpenURLParams& params,
      base::OnceCallback<void(content::NavigationHandle&)> navigation_handle_callback) override {
    if (params.disposition == WindowOpenDisposition::kCurrentTab) {
      content::NavigationController::LoadURLParams load(params);
      auto handle = source->GetController().LoadURLWithParams(load);
      if (handle && navigation_handle_callback) {
        std::move(navigation_handle_callback).Run(*handle);
      }
      return source;
    }
    RequestOpen(params.url, params.disposition);
    return nullptr;
  }
  content::WebContents* AddNewContents(content::WebContents*,
                                       std::unique_ptr<content::WebContents>,
                                       const GURL& target_url,
                                       WindowOpenDisposition disposition,
                                       const blink::mojom::WindowFeatures&,
                                       bool,
                                       bool*) override {
    // The shell opens the address as a tab of its own; the page Chrome made for it goes.
    RequestOpen(target_url, disposition);
    return nullptr;
  }
  content::KeyboardEventProcessingResult PreHandleKeyboardEvent(
      content::WebContents*,
      const input::NativeWebKeyboardEvent& event) override {
    if (event.GetType() != blink::WebInputEvent::Type::kRawKeyDown &&
        event.GetType() != blink::WebInputEvent::Type::kKeyUp) {
      return content::KeyboardEventProcessingResult::NOT_HANDLED;
    }
    const uint32_t modifiers = KeyModifiers(event.GetModifiers());
    for (const ReservedKey& key : ReservedKeys()) {
      if (key.windows_key_code == event.windows_key_code && key.modifiers == modifiers) {
        if (event.GetType() == blink::WebInputEvent::Type::kRawKeyDown && g_events.reserved_key) {
          Notify(g_events.reserved_key, id_, key.id);
        }
        return content::KeyboardEventProcessingResult::HANDLED;
      }
    }
    return content::KeyboardEventProcessingResult::NOT_HANDLED;
  }

 private:
  void ReportLoading(bool loading) {
    if (g_events.loading_changed) {
      auto& controller = contents_->GetController();
      Notify(g_events.loading_changed, id_, loading, controller.CanGoBack(), controller.CanGoForward());
    }
  }

  void RequestOpen(const GURL& url, WindowOpenDisposition disposition) {
    if (g_events.open_requested && url.is_valid()) {
      Notify(g_events.open_requested, id_, url.spec().c_str(),
                              disposition != WindowOpenDisposition::kNewBackgroundTab);
    }
  }

  const oa_chrome_page_id id_;
  std::unique_ptr<content::WebContents> contents_;
  std::unique_ptr<views::Widget> widget_;
  raw_ptr<views::WebView> web_view_ = nullptr;
};

Page* Find(oa_chrome_page_id page) {
  auto it = Pages().find(page);
  return it == Pages().end() ? nullptr : it->second.get();
}

}  // namespace

void SetProfile(Profile* profile) {
  g_profile = profile;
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
  const oa_chrome_page_id id = g_next_id++;
#if BUILDFLAG(IS_WIN)
  const gfx::AcceleratedWidget parent_widget = reinterpret_cast<HWND>(static_cast<uintptr_t>(parent));
#else
  const gfx::AcceleratedWidget parent_widget = static_cast<gfx::AcceleratedWidget>(parent);
#endif
  auto page = std::make_unique<Page>(id, parent_widget, gfx::Size(width, height), hidden);
  Page* raw = page.get();
  Pages()[id] = std::move(page);
  if (url && *url) {
    raw->Load(url);
  }
  // Reported once the shell's call returned, as CEF reports a page it made.
  base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(FROM_HERE, base::BindOnce([](oa_chrome_page_id id) {
                                                                if (Find(id) && g_events.page_created) {
                                                                  Notify(g_events.page_created, id);
                                                                }
                                                              },
                                                              id));
  return id;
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

void ClosePage(oa_chrome_page_id page) {
  auto it = Pages().find(page);
  if (it == Pages().end()) {
    return;
  }
  // Destroyed after the call that asked, never inside one of the page's own callbacks.
  std::unique_ptr<Page> closing = std::move(it->second);
  Pages().erase(it);
  base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
      FROM_HERE, base::BindOnce(
                     [](std::unique_ptr<Page> closing, oa_chrome_page_id page) {
                       closing.reset();
                       if (g_events.page_closed) {
                         Notify(g_events.page_closed, page);
                       }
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
    base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(FROM_HERE,
                                                                base::BindOnce(&ReportAllClosedIfQuitting));
    return;
  }
  for (oa_chrome_page_id page : pages) {
    ClosePage(page);
  }
}

}  // namespace openarc::embed
