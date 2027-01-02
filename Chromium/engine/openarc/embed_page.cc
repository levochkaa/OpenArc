// OpenArc's pages on Windows and Linux; see embed_page.h. The hidden Browser follows the macOS layer
// (chrome_page.mm); the widget set-up follows CEF's native widget delegate
// (libcef/browser/native/native_widget_delegate.cc, BSD license).

#include "openarc/embed_page.h"

#include "openarc/active_downloads.h"
#include "openarc/display_share.h"
#include "openarc/embed_display_share.h"
#include "openarc/embed_page_session.h"

#include <algorithm>
#include <map>
#include <memory>
#include <optional>
#include <set>
#include <string>
#include <string_view>
#include <tuple>
#include <utility>
#include <variant>
#include <vector>

#include "base/compiler_specific.h"
#include "base/functional/bind.h"
#include "base/functional/callback_helpers.h"
#include "base/files/file_path.h"
#include "base/json/json_writer.h"
#include "base/process/kill.h"
#include "base/memory/raw_ptr.h"
#include "base/memory/ref_counted.h"
#include "base/memory/weak_ptr.h"
#include "base/no_destructor.h"
#include "base/scoped_observation.h"
#include "base/strings/string_number_conversions.h"
#include "base/strings/string_split.h"
#include "base/strings/utf_string_conversions.h"
#include "base/task/single_thread_task_runner.h"
#include "base/timer/timer.h"
#include "base/unguessable_token.h"
#include "base/values.h"
#include "build/build_config.h"
#include "chrome/app/chrome_command_ids.h"
#include "chrome/browser/extensions/context_menu_matcher.h"
#include "chrome/browser/ui/views/renderer_context_menu/render_view_context_menu_views.h"
#include "chrome/browser/content_settings/host_content_settings_map_factory.h"
#include "chrome/browser/devtools/devtools_toggle_action.h"
#include "chrome/browser/devtools/devtools_window.h"
#include "chrome/browser/download/download_prefs.h"
#include "chrome/browser/media/webrtc/media_capture_devices_dispatcher.h"
#include "chrome/browser/media/webrtc/media_stream_capture_indicator.h"
#include "chrome/browser/browser_process.h"
#include "chrome/browser/lifetime/browser_shutdown.h"
#include "chrome/browser/openarc_engine_hooks.h"
#include "chrome/browser/openarc_permission_hooks.h"
#include "chrome/browser/ssl/chrome_security_state_util.h"
#include "chrome/common/chrome_isolated_world_ids.h"
#include "chrome/browser/profiles/profile.h"
#include "chrome/browser/profiles/profile_manager.h"
#include "chrome/browser/ui/browser_window/public/browser_window_interface.h"
#include "chrome/browser/ui/browser_window/public/global_browser_collection.h"
#include "chrome/browser/ui/browser_window/public/create_browser_window.h"
#include "chrome/browser/ui/tabs/tab_enums.h"
#include "ui/base/base_window.h"
#include "chrome/browser/ui/tabs/tab_muted_utils.h"
#include "chrome/browser/ui/tabs/tab_strip_model.h"
#include "chrome/browser/ui/tabs/tab_strip_model_observer.h"
#include "components/content_settings/core/browser/host_content_settings_map.h"
#include "components/content_settings/core/common/content_settings.h"
#include "components/content_settings/core/common/content_settings_types.h"
#include "components/download/public/common/download_item.h"
#include "components/download/public/common/download_source.h"
#include "components/download/public/common/download_url_parameters.h"
#include "components/javascript_dialogs/tab_modal_dialog_view.h"
#include "components/media_router/browser/media_router_dialog_controller.h"
#include "components/media_router/browser/media_router_metrics.h"
#include "components/find_in_page/find_result_observer.h"
#include "components/find_in_page/find_tab_helper.h"
#include "components/find_in_page/find_types.h"
#include "components/input/native_web_keyboard_event.h"
#include "components/password_manager/content/browser/openarc_password_hooks.h"
#include "components/permissions/permission_request.h"
#include "components/permissions/request_type.h"
#include "components/spellcheck/spellcheck_buildflags.h"
#include "printing/buildflags/buildflags.h"
#include "components/tabs/public/tab_interface.h"
#include "components/zoom/zoom_controller.h"
#include "content/public/browser/context_menu_params.h"
#include "content/public/browser/download_item_utils.h"
#include "content/public/browser/download_manager.h"
#include "content/public/browser/media_player_id.h"
#include "content/public/browser/media_session.h"
#include "content/public/browser/navigation_controller.h"
#include "content/public/browser/navigation_handle.h"
#include "content/public/browser/navigation_throttle.h"
#include "content/public/browser/navigation_throttle_registry.h"
#include "content/public/browser/render_process_host.h"
#include "content/public/browser/render_widget_host.h"
#include "content/public/browser/render_widget_host_observer.h"
#include "content/public/browser/render_widget_host_view.h"
#include "content/public/browser/save_page_type.h"
#include "content/public/browser/render_frame_host.h"
#include "content/public/browser/web_contents.h"
#include "content/public/browser/web_contents_observer.h"
#include "content/public/common/isolated_world_ids.h"
#include "content/public/common/referrer.h"
#include "net/traffic_annotation/network_traffic_annotation.h"
#include "openarc/embed_content_blocking.h"
#include "openarc/embed_extensions.h"
#include "openarc/embed_notifications.h"
#include "openarc/tab_pages.h"
#include "services/media_session/public/cpp/media_metadata.h"
#include "services/network/public/mojom/referrer_policy.mojom.h"
#include "third_party/blink/public/common/context_menu_data/edit_flags.h"
#include "third_party/blink/public/mojom/context_menu/context_menu.mojom.h"
#include "third_party/blink/public/common/input/web_input_event.h"
#include "third_party/blink/public/mojom/favicon/favicon_url.mojom.h"
#include "ui/aura/window.h"
#include "ui/aura/window_tree_host.h"
#include "ui/base/metadata/metadata_header_macros.h"
#include "ui/base/metadata/metadata_impl_macros.h"
#include "ui/base/page_transition_types.h"
#include "ui/base/window_open_disposition.h"
#include "ui/events/keycodes/keyboard_codes.h"
#include "ui/gfx/geometry/rect_conversions.h"
#include "ui/views/background.h"
#include "ui/views/controls/webview/openarc_hosted_page.h"
#include "ui/views/controls/webview/webview.h"
#include "ui/views/view.h"
#include "ui/views/widget/desktop_aura/desktop_native_widget_aura.h"
#include "ui/views/widget/widget.h"
#include "ui/views/widget/widget_observer.h"
#include "ui/gfx/codec/png_codec.h"
#include "url/gurl.h"
#include "url/origin.h"

#if BUILDFLAG(IS_LINUX)
#include "base/auto_reset.h"
#include "base/command_line.h"
#include "base/numerics/safe_conversions.h"
#include "base/task/bind_post_task.h"
#include "components/viz/common/frame_sinks/copy_output_request.h"
#include "components/viz/common/frame_sinks/copy_output_result.h"
#include "components/viz/host/host_frame_sink_manager.h"
#include "content/browser/compositor/surface_utils.h"
#include "content/browser/renderer_host/render_widget_host_view_base.h"
#include "ui/base/clipboard/clipboard.h"
#include "ui/base/clipboard/clipboard_monitor.h"
#include "ui/base/clipboard/clipboard_observer.h"
#include "ui/base/clipboard/scoped_clipboard_writer.h"
#include "ui/base/ime/input_method.h"
#include "ui/base/ime/text_input_client.h"
#include "ui/compositor/layer.h"
#include "ui/events/event.h"
#include "ui/gfx/x/connection.h"
#include "ui/gfx/x/xproto.h"
#endif
#if BUILDFLAG(IS_WIN)
#include <windows.h>
#endif
#if BUILDFLAG(ENABLE_PRINTING) && BUILDFLAG(ENABLE_BASIC_PRINT_DIALOG)
#include "chrome/browser/printing/print_view_manager_common.h"
#endif
#if BUILDFLAG(ENABLE_SPELLCHECK)
#include "chrome/browser/spellchecker/spellcheck_custom_dictionary.h"
#include "chrome/browser/spellchecker/spellcheck_factory.h"
#include "chrome/browser/spellchecker/spellcheck_service.h"
#endif

namespace openarc::embed {

namespace {

// With Ozone headless the engine owns an offscreen Aura root per page. GPUI composites
// the resulting frame into its Wayland surface and routes page input back to Aura.
bool OffscreenPages() {
#if BUILDFLAG(IS_LINUX)
  static const bool offscreen =
      base::CommandLine::ForCurrentProcess()->GetSwitchValueASCII("ozone-platform") == "headless";
  return offscreen;
#else
  return false;
#endif
}

oa_chrome_events g_events = {};

// Calls one of the shell's event functions. They live in the shell's library, outside Chrome, so control-flow
// integrity's indirect-call check would stop the call.
template <typename Function, typename... Arguments>
DISABLE_CFI_ICALL void CallShell(Function function, Arguments... arguments) {
  if (function) {
    function(arguments...);
  }
}

template <typename Function, typename... Arguments>
void Notify(Function function, Arguments... arguments) {
  CallShell(function, g_events.context, arguments...);
}

// Asks one of the shell's functions that answers (hands_over, opens_elsewhere); false without one.
template <typename Function, typename... Arguments>
DISABLE_CFI_ICALL bool Ask(Function function, Arguments... arguments) {
  return function && function(g_events.context, arguments...);
}

// A global, not a member: raw_ptr would need an exit-time destructor.
Profile* g_profile = nullptr;
oa_chrome_page_id g_next_id = 1;
bool g_quitting = false;
// ClosePage removes the ID immediately. Its widget and the hidden browser's tab
// live until the posted close runs on the UI thread, even for a pre-quit close.
size_t g_pending_page_closes = 0;
// While OpenArc adds a page of its own to a host's tab strip, which is no page Chrome opened.
bool g_adding_own_page = false;
void (*g_quit_done)() = nullptr;
// The page that took the keyboard last, which gets it back from a hidden window that took it (Windows).
oa_chrome_page_id g_focused_page = 0;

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

// The modifier a key is, as OA_CHROME_KEY_ flags; 0 for any other key.
uint32_t ModifierOfKey(int windows_key_code) {
  switch (windows_key_code) {
    case ui::VKEY_SHIFT:
    case ui::VKEY_LSHIFT:
    case ui::VKEY_RSHIFT:
      return OA_CHROME_KEY_SHIFT;
    case ui::VKEY_CONTROL:
    case ui::VKEY_LCONTROL:
    case ui::VKEY_RCONTROL:
      return OA_CHROME_KEY_CONTROL;
    case ui::VKEY_MENU:
    case ui::VKEY_LMENU:
    case ui::VKEY_RMENU:
      return OA_CHROME_KEY_ALT;
    case ui::VKEY_LWIN:
    case ui::VKEY_RWIN:
      return OA_CHROME_KEY_COMMAND;
    default:
      return 0;
  }
}

void Later(base::OnceClosure task) {
  base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(FROM_HERE, std::move(task));
}

#if BUILDFLAG(IS_LINUX)
// Ozone headless uses ClipboardNonBacked. Only forward its ordinary clipboard
// writes, never the primary selection. The shell imports text on explicit paste.
class PageClipboard : public ui::ClipboardObserver {
 public:
  static PageClipboard& Get() {
    static base::NoDestructor<PageClipboard> clipboard;
    return *clipboard;
  }

  void SetSink(void (*sink)(const char*)) {
    pending_.InvalidateWeakPtrs();
    if (!sink_ && sink) {
      ui::ClipboardMonitor::GetInstance()->AddObserver(this);
    } else if (sink_ && !sink) {
      ui::ClipboardMonitor::GetInstance()->RemoveObserver(this);
    }
    sink_ = sink;
  }

  void Import(const char* text) {
    // ClipboardNonBacked notifies synchronously on Clear and on writer destruction.
    pending_.InvalidateWeakPtrs();
    base::AutoReset<bool> importing(&importing_, true);
    if (!text || !*text) {
      ui::Clipboard::GetForCurrentThread()->Clear(ui::ClipboardBuffer::kCopyPaste);
      return;
    }
    ui::ScopedClipboardWriter writer(ui::ClipboardBuffer::kCopyPaste);
    writer.WriteText(base::UTF8ToUTF16(text));
  }

  void OnClipboardDataChanged() override {
    if (importing_ || !sink_) {
      return;
    }
    // Leave Chrome's write stack before entering GPUI. A newer write, import
    // or unregistration supersedes callbacks still queued on the UI thread.
    pending_.InvalidateWeakPtrs();
    ui::Clipboard::GetForCurrentThread()->ReadText(
        ui::ClipboardBuffer::kCopyPaste, std::nullopt,
        base::BindPostTaskToCurrentDefault(
            base::BindOnce(&PageClipboard::Publish, pending_.GetWeakPtr())));
  }

 private:
  void Publish(std::u16string text) {
    if (!text.empty()) {
      CallShell(sink_, base::UTF16ToUTF8(text).c_str());
    }
  }

  bool importing_ = false;
  void (*sink_)(const char*) = nullptr;
  base::WeakPtrFactory<PageClipboard> pending_{this};
};
#endif

// Closes the shell's beforeunload dialogs of a page that went (defined with the dialogs below).
void CloseStandaloneDialogs(oa_chrome_page_id page);

// The shell's document_scripts hands each script here.
void AddDocumentScript(void* list, const char* script) {
  if (script && *script) {
    static_cast<std::vector<std::string>*>(list)->push_back(script);
  }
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
  // The hidden browser must not clone a tab's layer for its close animation
  // while that layer still belongs to a separate page widget.
  if (!g_quit_done || !Pages().empty() || g_pending_page_closes != 0) {
    return;
  }
  auto done = std::exchange(g_quit_done, nullptr);
  Notify(g_events.all_pages_closed);
  done();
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

#if BUILDFLAG(IS_WIN)
void ReturnKeyboardToPage();

// The hidden window never shows, yet Windows activates it when Chrome focuses something of its own in it (giving a
// page the keyboard activates its tab there, and Chrome 160 then focuses the window's views): it would keep the
// keyboard, which neither the page nor the shell's window then gets. It goes back to the page that took it.
class HiddenWindowActivationGuard : public views::WidgetObserver {
 public:
  void OnWidgetActivationChanged(views::Widget* widget, bool active) override {
    if (active) {
      Later(base::BindOnce(&ReturnKeyboardToPage));
    }
  }
  void OnWidgetDestroying(views::Widget* widget) override { widget->RemoveObserver(this); }
};

HiddenWindowActivationGuard& HiddenWindowActivation() {
  static base::NoDestructor<HiddenWindowActivationGuard> guard;
  return *guard;
}
#endif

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
#if BUILDFLAG(IS_WIN)
    widget->AddObserver(&HiddenWindowActivation());
#endif
  }
  auto* host = new PageHost(browser);
  Hosts()[profile] = host;
  return host;
}

// Keep Chrome's command delegate alive while the shell shows the menu. Only return commands
// offered at this point in this document, including children of extension and autofill submenus.
class PageMenu {
 public:
  PageMenu(content::RenderFrameHost& frame, const content::ContextMenuParams& params)
      : menu_(RenderViewContextMenuViews::Create(frame, params, true, true)) {
    menu_->Init();
  }

  base::ListValue Items() {
    base::ListValue items;
    Append(menu_->menu_model(), "", 0, true, items);
    return items;
  }

  void Choose(const std::string& key) {
    auto it = commands_.find(key);
    if (it != commands_.end() && menu_->IsCommandIdEnabled(it->second)) {
      menu_->ExecuteCommand(it->second, 0);
    }
  }

 private:
  static std::string Group(int id) {
    if (extensions::ContextMenuMatcher::IsExtensionsCustomCommandId(id))
      return "extension";
    if ((id >= IDC_CONTENT_CONTEXT_AUTOFILL_FEEDBACK &&
         id <= IDC_CONTENT_CONTEXT_AUTOFILL_FALLBACK_PASSWORDS_USE_PASSKEY_FROM_ANOTHER_DEVICE) ||
        id == IDC_CONTENT_CONTEXT_GENERATEPASSWORD || id == IDC_CONTENT_CONTEXT_SHOWALLSAVEDPASSWORDS ||
        id == IDC_CONTENT_CONTEXT_USE_PASSKEY_FROM_ANOTHER_DEVICE)
      return "autofill";
    if (RenderViewContextMenuBase::IsContentCustomCommandId(id))
      return "custom";
    switch (id) {
      case IDC_CONTENT_CONTEXT_PICTUREINPICTURE: return "pictureInPicture";
      case IDC_CONTENT_CONTEXT_LOOP: return "loop";
      case IDC_CONTENT_CONTEXT_CONTROLS: return "controls";
      case IDC_CONTENT_CONTEXT_SAVEVIDEOFRAMEAS: return "saveVideoFrameAs";
      case IDC_CONTENT_CONTEXT_COPYVIDEOFRAME: return "copyVideoFrame";
      default: return "";
    }
  }

  void Append(const ui::MenuModel& model, const std::string& parent, int depth,
              bool enabled, base::ListValue& items) {
    if (depth > 8)
      return;
    for (size_t i = 0; i < model.GetItemCount(); ++i) {
      if (model.GetTypeAt(i) == ui::MenuModel::TYPE_SEPARATOR || !model.IsVisibleAt(i))
        continue;
      const int id = model.GetCommandIdAt(i);
      const std::string group = parent.empty() ? Group(id) : parent;
      if (group.empty())
        continue;
      const bool active = enabled && model.IsEnabledAt(i);
      auto* submenu = model.GetSubmenuModelAt(i);
      base::DictValue entry;
      const std::string key = token_ + ":" + base::NumberToString(items.size());
      entry.Set("key", key);
      entry.Set("group", group);
      entry.Set("title", model.GetLabelAt(i));
      entry.Set("enabled", active);
      entry.Set("checked", model.IsItemCheckedAt(i));
      entry.Set("depth", depth);
      entry.Set("submenu", submenu != nullptr);
      items.Append(std::move(entry));
      if (submenu) {
        Append(*submenu, group, depth + 1, active, items);
      } else if (active && model.GetTypeAt(i) != ui::MenuModel::TYPE_TITLE) {
        commands_.emplace(key, id);
      }
    }
  }

  const std::string token_ = base::UnguessableToken::Create().ToString();
  std::unique_ptr<RenderViewContextMenu> menu_;
  std::map<std::string, int> commands_;
};

// Fills a page's window: the page at its frame, or all over the window without one.
class PageHolderView : public views::View {
  METADATA_HEADER(PageHolderView, views::View)

 public:
  const std::optional<gfx::Rect>& frame() const { return frame_; }

  void SetFrame(std::optional<gfx::Rect> frame) {
    frame_ = frame;
    Fit();
  }

  // The page's own color, for the part of its frame an older picture does not reach.
  void SetPageColor(SkColor color) {
    if (color_ != color) {
      color_ = color;
      SetBackground(views::CreateSolidBackground(color));
    }
  }

  void Fit() {
    for (views::View* page : children()) {
      page->SetBoundsRect(frame_.value_or(GetLocalBounds()));
    }
  }

  void OnBoundsChanged(const gfx::Rect& previous_bounds) override { Fit(); }

 private:
  std::optional<gfx::Rect> frame_;
  std::optional<SkColor> color_;
};

BEGIN_METADATA(PageHolderView)
END_METADATA

class Page : public content::WebContentsObserver,
             public content::RenderWidgetHostObserver,
             public find_in_page::FindResultObserver {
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
    menu_.reset();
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
  // The page's own window, while it has one.
  gfx::AcceleratedWidget native_window() const {
    return widget_ ? widget_->GetNativeWindow()->GetHost()->GetAcceleratedWidget() : gfx::kNullAcceleratedWidget;
  }

  // The same as Chrome's own code names it, to put its dialogs over.
  gfx::NativeWindow dialog_window() const { return widget_ ? widget_->GetNativeWindow() : gfx::NativeWindow(); }

  // The page's area while it shows, in DIPs.
  gfx::Size shown_size() const {
    return widget_ && widget_->IsVisible() && contents_ ? contents_->GetContainerBounds().size() : gfx::Size();
  }

  // One of Chrome's own dialogs over the page (an extension's install prompt), which stands in the page's root window,
  // beside the page.
  views::Widget* Dialog() const {
    if (!widget_) {
      return nullptr;
    }
    for (views::Widget* child : views::Widget::GetAllChildWidgets(widget_->GetNativeWindow()->GetRootWindow())) {
      if (child != widget_.get() && child->IsVisible() && !child->IsClosed()) {
        return child;
      }
    }
    return nullptr;
  }

  // Ozone headless uses a separate Aura root. Other pages are children of `parent`.
  void Attach(gfx::AcceleratedWidget parent, const gfx::Size& size, bool hidden) {
    if (widget_ || !contents_) {
      return;
    }
    widget_ = std::make_unique<views::Widget>();
    views::Widget::InitParams params(views::Widget::InitParams::CLIENT_OWNS_WIDGET,
                                     OffscreenPages() ? views::Widget::InitParams::TYPE_WINDOW_FRAMELESS
                                                      : views::Widget::InitParams::TYPE_CONTROL);
    if (!OffscreenPages()) {
      params.parent_widget = parent;
      params.child = true;
    }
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
    auto* holder = widget_->SetContentsView(std::make_unique<PageHolderView>());
    web_view_ = holder->AddChildView(std::move(web_view));
    holder->Fit();
    SetHidden(hidden);
  }

  void Load(const std::string& url) {
    content::NavigationController::LoadURLParams params((GURL(url)));
    params.transition_type = ui::PAGE_TRANSITION_TYPED;
    params.should_replace_current_entry = ReplacesBlankStart(contents_->GetController());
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
      case OA_CHROME_PAGE_RELOAD_IGNORING_CACHE:
        controller.Reload(content::ReloadType::BYPASSING_CACHE, true);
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
#if BUILDFLAG(IS_WIN)
      // On Windows the page's view lost its window and drew nothing once hidden and shown again; attached anew, it
      // gets its windows back.
      if (web_view_) {
        web_view_->SetWebContents(nullptr);
        web_view_->SetWebContents(contents_);
      }
#endif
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
    if (!widget_) {
      return;
    }
    if (OffscreenPages()) {
      if (focus) {
        g_focused_page = id_;
        widget_->Activate();
        FocusContents();
      } else {
        widget_->Deactivate();
      }
      return;
    }
    if (!focus) {
      return;
    }
    g_focused_page = id_;
    gfx::AcceleratedWidget window = widget_->GetNativeWindow()->GetHost()->GetAcceleratedWidget();
#if BUILDFLAG(IS_LINUX)
    x11::Connection::Get()->SetInputFocus(x11::InputFocus::Parent, static_cast<x11::Window>(window),
                                          x11::Time::CurrentTime);
    // Sent now. Left in Chrome's queue it would go out with a later request, tens of milliseconds on, and take the
    // keyboard from a pop-up of the shell's that opened meanwhile.
    x11::Connection::Get()->Flush();
#elif BUILDFLAG(IS_WIN)
    ::SetFocus(window);
#endif
    FocusContents();
  }

  // The keyboard goes to the dialog over the page while there is one.
  void FocusContents() {
    if (views::Widget* dialog = Dialog()) {
      dialog->Activate();
    } else {
      contents_->Focus();
    }
  }

#if BUILDFLAG(IS_LINUX)
  // The Aura display is shared by all headless windows. Keep the screen's scale
  // untouched so two pages on different Wayland outputs can render concurrently.
  void SetPageScale(float scale) {
    if (!OffscreenPages() || !(scale >= 0.5f && scale <= 8.f)) {
      return;
    }
    page_scale_ = scale;
    ApplyPageScale(contents_->GetRenderWidgetHostView());
  }

  // A cross-site navigation can swap in a new renderer. Give it this
  // page's scale before the document starts, including a restored frame.
  void RenderFrameCreated(content::RenderFrameHost* frame) override {
    if (page_scale_ && !frame->GetParentOrOuterDocument()) {
      ApplyPageScale(frame->GetView());
    }
  }

  void RenderFrameHostChanged(content::RenderFrameHost*, content::RenderFrameHost* frame) override {
    if (page_scale_ && frame && !frame->GetParentOrOuterDocument()) {
      ApplyPageScale(frame->GetView());
    }
  }

  void ApplyPageScale(content::RenderWidgetHostView* view) {
    if (!view || !widget_) {
      return;
    }
    auto* host = widget_->GetNativeWindow()->GetHost();
    auto* renderer = static_cast<content::RenderWidgetHostViewBase*>(view);
    const float factor = page_scale_ / host->device_scale_factor();
    if (renderer->GetScaleOverrideForCapture() != factor) {
      renderer->SetScaleOverrideForCapture(factor);
    }
  }

  // Changes when the page may show new pixels. Asked right before the copy, on the same pipe to Viz: damage this copy
  // misses changes the next answer.
  uint64_t FrameSerial() {
    auto* view = contents_ ? contents_->GetRenderWidgetHostView() : nullptr;
    // CopyFromSurface adds HTML form popups from surfaces of their own, and leaves one out when its copy fails. A
    // dialog over the page draws outside the page's surface.
    if (!view || !view->IsShowing() || HasFormPopup(contents_) || Dialog()) {
      return 0;
    }
    auto* manager = content::GetHostFrameSinkManager();
    if (!manager) {
      return 0;
    }
    auto* renderer = static_cast<content::RenderWidgetHostViewBase*>(view);
    const FrameSource source{
        manager->GetAggregatedDamageSerial(renderer->GetFrameSinkId()),
        view->GetViewBounds().size(), renderer->GetScaleOverrideForCapture()};
    if (!source.damage) {
      return 0;
    }
    if (source != frame_source_) {
      frame_source_ = source;
      ++frame_serial_;
    }
    return frame_serial_;
  }

  // Copies the page's root window with the dialog over it, which the page's own surface does not have.
  void CopyWithDialog(base::OnceCallback<void(const SkBitmap&)> done) {
    ui::Layer* layer = widget_->GetNativeWindow()->GetRootWindow()->layer();
    // The first answer counts: the copy, or no picture when the window draws nothing for a while, as CopyFromSurface
    // gives up too. The shell reads one frame at a time and would wait for it forever.
    auto reply = base::MakeRefCounted<base::RefCountedData<base::OnceCallback<void(const SkBitmap&)>>>(std::move(done));
    auto answer = [](decltype(reply) reply, const SkBitmap& bitmap) {
      if (reply->data) {
        std::move(reply->data).Run(bitmap);
      }
    };
    auto request = std::make_unique<viz::CopyOutputRequest>(
        viz::CopyOutputRequest::ResultFormat::RGBA, viz::CopyOutputRequest::ResultDestination::kSystemMemory,
        base::BindOnce(
            [](decltype(answer) answer, decltype(reply) reply, std::unique_ptr<viz::CopyOutputResult> result) {
              answer(reply, result->IsEmpty() ? SkBitmap() : result->ScopedAccessSkBitmap().GetOutScopedBitmap());
            },
            answer, reply));
    request->set_result_task_runner(base::SingleThreadTaskRunner::GetCurrentDefault());
    request->set_area(gfx::Rect(layer->size()));
    // The picture's pixels to a DIP are those of the output the page is on, not of the screen the engine draws for.
    if (page_scale_) {
      constexpr int kSteps = 120;
      request->SetUniformScaleRatio(kSteps, std::max(1, base::ClampRound(page_scale_ * kSteps)));
    }
    layer->RequestCopyOfOutput(std::move(request));
    base::SingleThreadTaskRunner::GetCurrentDefault()->PostDelayedTask(
        FROM_HERE, base::BindOnce(answer, reply, SkBitmap()), base::Milliseconds(250));
  }

  // An embedded page keeps its popups to itself, but Chromium shows them over the outermost view.
  static bool HasFormPopup(content::WebContents* contents) {
    return !contents->GetPopupWidgets().empty() ||
           std::ranges::any_of(contents->GetInnerWebContents(), &Page::HasFormPopup);
  }
#endif

  void SetFrame(int x, int y, int width, int height) {
    if (!widget_ || width <= 0 || height <= 0) {
      return;
    }
    float scale = widget_->GetNativeWindow()->GetHost()->device_scale_factor();
    if (scale <= 0) {
      scale = 1;
    }
    // A pixel of the page under the frame's edge rather than a gap beside it, where the scale is no whole number.
    const gfx::Rect frame = gfx::ToEnclosingRect(gfx::RectF(x / scale, y / scale, width / scale, height / scale));
    // One size at a time: a newer one would start the wait anew, and a page whose edge keeps moving would show none
    // of them until it stops.
    if (frame_wait_.IsRunning()) {
      next_frame_ = frame;
    } else {
      ShowFrame(frame);
    }
  }

  void ShowFrame(const gfx::Rect& frame) {
    auto* holder = static_cast<PageHolderView*>(widget_->GetContentsView());
    const std::optional<gfx::Rect> before = holder->frame();
    // The window's picture with the page at its new size waits this long for the page to draw it. The first size is
    // no change to wait for.
    constexpr uint32_t kFramesToWait = 12;
    auto* renderer = contents_ && before ? contents_->GetRenderWidgetHostView() : nullptr;
    if (renderer) {
      renderer->SetForceSpecifiedDeadline(kFramesToWait);
    }
    holder->SetPageColor(contents_ ? contents_->GetBackgroundColor().value_or(SK_ColorWHITE) : SK_ColorWHITE);
    holder->SetFrame(frame);
    if (!renderer) {
      return;
    }
    renderer->SetForceSpecifiedDeadline(std::nullopt);
    if (before->size() != frame.size() && renderer->IsShowing()) {
      frame_drawing_.Reset();
      frame_drawing_.Observe(renderer->GetRenderWidgetHost());
      frame_wait_.Start(FROM_HERE, base::Milliseconds(200), this, &Page::FrameDrawn);
    }
  }

  // The page drew the size it was last given, or did not answer in time.
  void FrameDrawn() {
    frame_drawing_.Reset();
    if (std::optional<gfx::Rect> frame = std::exchange(next_frame_, std::nullopt); frame && widget_) {
      ShowFrame(*frame);
    }
  }

  void RenderWidgetHostDidUpdateVisualProperties(content::RenderWidgetHost*) override {
    // The host is still taking the new size in.
    frame_wait_.Start(FROM_HERE, base::TimeDelta(), this, &Page::FrameDrawn);
  }

  void RenderWidgetHostDestroyed(content::RenderWidgetHost*) override {
    frame_drawing_.Reset();
    frame_wait_.Start(FROM_HERE, base::TimeDelta(), this, &Page::FrameDrawn);
  }

  void SetBounds(int width, int height) {
    if (!widget_) {
      return;
    }
    frame_drawing_.Reset();
    frame_wait_.Stop();
    next_frame_.reset();
    static_cast<PageHolderView*>(widget_->GetContentsView())->SetFrame(std::nullopt);
    // Device pixels to the widget's DIPs.
#if BUILDFLAG(IS_LINUX)
    if (page_scale_) {
      widget_->SetBounds(gfx::Rect(0, 0, base::ClampRound(width / page_scale_),
                                   base::ClampRound(height / page_scale_)));
      return;
    }
#endif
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

  // The shell can reserve a shortcut before dispatch or take it only when the page did not handle it.
  int HandleKey(const input::NativeWebKeyboardEvent& event, bool unhandled) {
    if (event.GetType() != blink::WebInputEvent::Type::kRawKeyDown &&
        (unhandled || event.GetType() != blink::WebInputEvent::Type::kKeyUp)) {
      return 0;
    }
    uint32_t modifiers = KeyModifiers(event.GetModifiers());
    if (unhandled) {
      modifiers |= OA_CHROME_KEY_UNHANDLED;
    }
    // Escape takes the page out of fullscreen before the page sees it, as Chrome's own window does.
    if (fullscreen_ && event.windows_key_code == ui::VKEY_ESCAPE && modifiers == 0) {
      if (event.GetType() == blink::WebInputEvent::Type::kRawKeyDown) {
        contents_->ExitFullscreen(/*will_cause_resize=*/true);
      }
      return 1;
    }
    if (event.GetType() == blink::WebInputEvent::Type::kKeyUp) {
      if (const uint32_t released = ModifierOfKey(event.windows_key_code)) {
        Notify(g_events.modifier_released, id_, modifiers & ~released);
      }
    }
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

  // Element fullscreen (the Fullscreen API): the shell gives the page its whole window, and Chrome's own window,
  // never shown, stays as it is.
  bool fullscreen() const { return fullscreen_; }
  void SetFullscreen(bool enter) {
    if (fullscreen_ == enter) {
      return;
    }
    fullscreen_ = enter;
    Notify(g_events.fullscreen_changed, id_, enter);
    // The page lays out at its new size once it knows its fullscreen state.
    Later(base::BindOnce(
        [](base::WeakPtr<content::WebContents> contents) {
          if (contents) {
            if (content::RenderWidgetHostView* view = contents->GetRenderWidgetHostView()) {
              view->GetRenderWidgetHost()->SynchronizeVisualProperties();
            }
          }
        },
        contents_->GetWeakPtr()));
  }
  void ExitFullscreen() {
    if (contents_ && fullscreen_) {
      contents_->ExitFullscreen(/*will_cause_resize=*/true);
    }
  }

  // The frame and point of the page's last context menu, which page_context_command acts on.
  base::ListValue OpenMenu(content::RenderFrameHost& frame, const content::ContextMenuParams& params) {
    menu_frame_ = frame.GetGlobalId();
    menu_ = std::make_unique<PageMenu>(frame, params);
    return menu_->Items();
  }
  void ChooseMenuItem(const std::string& key) {
    auto* frame = content::RenderFrameHost::FromID(menu_frame_);
    if (menu_ && frame && frame->IsActive() && content::WebContents::FromRenderFrameHost(frame) == contents_) {
      auto menu = std::move(menu_);
      menu->Choose(key);
    }
  }
  content::RenderFrameHost* ContextMenuFrame() const {
    content::RenderFrameHost* frame = content::RenderFrameHost::FromID(menu_frame_);
    if (frame && content::WebContents::FromRenderFrameHost(frame) == contents_) {
      return frame;
    }
    return contents_ ? contents_->GetPrimaryMainFrame() : nullptr;
  }

  // content::WebContentsObserver
  void DidFinishNavigation(content::NavigationHandle* navigation) override {
    if (navigation->HasCommitted() && !navigation->IsSameDocument() &&
        (navigation->IsInPrimaryMainFrame() || navigation->GetRenderFrameHost()->GetGlobalId() == menu_frame_)) {
      menu_.reset();
    }
    if (navigation->IsInPrimaryMainFrame() && navigation->HasCommitted()) {
      Notify(g_events.address_changed, id_, contents_->GetLastCommittedURL().spec().c_str());
      // A page that Back or Forward restores from the back-forward cache sets no title, so TitleWasSet never comes.
      Notify(g_events.title_changed, id_, base::UTF16ToUTF8(contents_->GetTitle()).c_str());
      // The shell drops the previous document's verdict on navigation, even if both connections are secure.
      security_level_ = -1;
      DidChangeVisibleSecurityState();
    }
    if (navigation->HasCommitted() && !navigation->IsSameDocument() && !navigation->IsErrorPage()) {
      RunDocumentScripts(navigation->GetRenderFrameHost());
    }
  }
  void TitleWasSet(content::NavigationEntry*) override {
    Notify(g_events.title_changed, id_, base::UTF16ToUTF8(contents_->GetTitle()).c_str());
  }
  void DidChangeVisibleSecurityState() override {
    // This port displays the committed URL, even while another navigation is pending.
    if (!contents_) {
      return;
    }
    const int level = static_cast<int>(chrome_security_state::GetCommittedSecurityLevel(contents_));
    if (level != security_level_) {
      security_level_ = level;
      ReportSecurityChanged(id_, contents_->GetLastCommittedURL().spec().c_str(), level);
    }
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
    g_focused_page = id_;
    BecomeActiveTab();
    Notify(g_events.page_focused, id_);
  }
  void OnAudioStateChanged(bool audible) override {
    Notify(g_events.audible_changed, id_, audible);
    audible_ = audible;
    ReportMedia();
  }
  void MediaStartedPlaying(const MediaPlayerInfo& info, const content::MediaPlayerId& id) override {
    playing_.insert(id);
    stopped_.erase(id);
    if (info.has_video) {
      videos_.insert(id);
    }
    ReportMedia();
  }
  void MediaStoppedPlaying(const MediaPlayerInfo& info,
                           const content::MediaPlayerId& id,
                           WebContentsObserver::MediaStoppedReason reason) override {
    playing_.erase(id);
    stopped_.insert(id);
    ReportMedia();
  }
  void MediaDestroyed(const content::MediaPlayerId& id) override {
    playing_.erase(id);
    stopped_.erase(id);
    videos_.erase(id);
    ReportMedia();
  }
  void MediaPictureInPictureChanged(bool active) override {
    Notify(g_events.picture_in_picture_changed, id_, active);
  }
  void PrimaryMainFrameRenderProcessGone(base::TerminationStatus status) override {
    Notify(g_events.render_process_gone, id_, static_cast<int>(status));
  }
  void WebContentsDestroyed() override {
    menu_.reset();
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
    CancelDisplayRequests(id);
    CloseStandaloneDialogs(id);
    // A page Chrome closes as it ends by itself (a signal, the end of the desktop session) keeps its tab for the next
    // launch.
    if (g_quitting || (!browser_shutdown::IsTryingToQuit() && !browser_shutdown::HasShutdownStarted())) {
      Notify(g_events.page_closed, id);
    }
    ReportAllClosedIfQuitting();
  }

  void ReportLoading(bool loading) {
    auto& controller = contents_->GetController();
    Notify(g_events.loading_changed, id_, loading, controller.CanGoBack(), controller.CanGoForward());
    // A Media Session's title may come with the page's own changes.
    if (!loading) {
      ReportMedia();
    }
  }

  // What the page plays, as the macOS layer reports it: playing while a player plays, paused while one that stopped
  // is still on the page, video when one has a picture, and the Media Session's title.
  void ReportMedia() {
    if (!contents_) {
      return;
    }
    const bool playing = !playing_.empty();
    const bool paused = playing_.empty() && !stopped_.empty();
    const bool video = !videos_.empty();
    std::string title;
    if (content::MediaSession* session = content::MediaSession::GetIfExists(contents_)) {
      title = base::UTF16ToUTF8(session->GetMediaSessionMetadata().title);
    }
    if (reported_media_ && audible_ == reported_audible_ && playing == reported_playing_ &&
        paused == reported_paused_ && video == reported_video_ && title == reported_title_) {
      return;
    }
    reported_media_ = true;
    reported_audible_ = audible_;
    reported_playing_ = playing;
    reported_paused_ = paused;
    reported_video_ = video;
    reported_title_ = title;
    Notify(g_events.media_changed, id_, audible_, playing, paused, video, title.c_str());
  }

  void RunDocumentScripts(content::RenderFrameHost* frame);

  const oa_chrome_page_id id_;
  raw_ptr<content::WebContents> contents_;
  bool fullscreen_ = false;
  // The last level security_changed reported; -1 before the first.
  int security_level_ = -1;
  content::GlobalRenderFrameHostId menu_frame_;
  std::unique_ptr<PageMenu> menu_;
  bool audible_ = false;
  std::set<content::MediaPlayerId> playing_;
  std::set<content::MediaPlayerId> stopped_;
  std::set<content::MediaPlayerId> videos_;
  bool reported_media_ = false;
  bool reported_audible_ = false;
  bool reported_playing_ = false;
  bool reported_paused_ = false;
  bool reported_video_ = false;
  std::string reported_title_;
#if BUILDFLAG(IS_LINUX)
  struct FrameSource {
    uint64_t damage = 0;
    gfx::Size size;
    float scale = 0;
    bool operator==(const FrameSource&) const = default;
  };
  float page_scale_ = 0;
  FrameSource frame_source_;
  uint64_t frame_serial_ = 0;
#endif
  std::unique_ptr<views::Widget> widget_;
  raw_ptr<views::WebView> web_view_ = nullptr;
  // Runs while the page draws the size it was last given; `next_frame_` is the newest frame asked for since.
  base::OneShotTimer frame_wait_;
  std::optional<gfx::Rect> next_frame_;
  base::ScopedObservation<content::RenderWidgetHost, content::RenderWidgetHostObserver> frame_drawing_{this};
  base::ScopedObservation<find_in_page::FindTabHelper, find_in_page::FindResultObserver> find_observation_{this};
};

// A frame's new document starts: the shell's scripts for it run in the page's own world, as the macOS layer runs
// them.
void Page::RunDocumentScripts(content::RenderFrameHost* frame) {
  if (!frame || !g_events.document_scripts) {
    return;
  }
  std::vector<std::string> scripts;
  Notify(g_events.document_scripts, id_, frame->GetLastCommittedURL().spec().c_str(),
         frame->GetOutermostMainFrame()->GetLastCommittedURL().spec().c_str(),
         frame->GetParentOrOuterDocument() == nullptr, &AddDocumentScript, static_cast<void*>(&scripts));
  for (const std::string& script : scripts) {
    frame->ExecuteJavaScriptForTests(base::UTF8ToUTF16(script), base::NullCallback(),
                                     content::ISOLATED_WORLD_ID_GLOBAL);
  }
}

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
    const auto& original = profile->GetOriginalProfile()->GetPath();
    const auto owner = managers_.emplace(manager, Owner{profile->IsOffTheRecord(), original.BaseName().AsUTF8Unsafe()});
    manager->AddObserver(this);
    ApplyDirectory(manager, owner.first->second.profile);
  }

  // Older shells supply just one directory. New shells ask us to refresh every manager's own folder.
  void SetDirectory(const base::FilePath& directory) {
    directory_ = directory;
    for (const auto& [manager, owner] : managers_) {
      ApplyDirectory(manager, owner.profile);
    }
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
    oa_chrome_page_id private_page = 0;
    if (owner->second.off_the_record) {
      // A private transfer must never become an unscoped event when the source page closes.
      Page* page = PageFor(content::DownloadItemUtils::GetWebContents(item));
      if (!page) {
        return;
      }
      private_page = page->id();
    }
    if (active_.Track(item, private_page, this)) {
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
  void Report(download::DownloadItem* item);

  void ApplyDirectory(content::DownloadManager* manager, const std::string& profile) {
    base::FilePath directory = directory_;
    if (auto resolve = MoreEvents().download_directory) {
      directory.clear();
      CallShell(resolve, profile.c_str(), &directory, [](void* result, const char* path) {
        if (path && *path) {
          *static_cast<base::FilePath*>(result) = base::FilePath::FromUTF8Unsafe(path);
        }
      });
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

  struct Owner {
    bool off_the_record;
    std::string profile;
  };
  std::map<raw_ptr<content::DownloadManager>, Owner> managers_;
  ActiveDownloads<raw_ptr<download::DownloadItem>, oa_chrome_page_id> active_;
  base::FilePath directory_;
};

DownloadsWatch& Downloads() {
  static base::NoDestructor<DownloadsWatch> watch;
  return *watch;
}

void DownloadsWatch::Report(download::DownloadItem* item) {
  const auto transfer = active_.Snapshot(item, this);
  if (!transfer || !g_events.download_updated) {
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
      if (item->IsDangerous()) {
        state = item->IsInsecure() ? OA_CHROME_DOWNLOAD_INSECURE_HARMFUL : OA_CHROME_DOWNLOAD_HARMFUL;
      } else if (item->IsInsecure()) {
        state = OA_CHROME_DOWNLOAD_INSECURE;
      }
      break;
  }
  const oa_chrome_page_id id = transfer->owner ? transfer->owner : (page ? page->id() : 0);
  Notify(g_events.download_updated, id, transfer->identifier,
         item->GetFileNameToReportUser().AsUTF8Unsafe().c_str(), item->GetURL().spec().c_str(),
         item->GetTargetFilePath().AsUTF8Unsafe().c_str(), item->GetReceivedBytes(), item->GetTotalBytes(),
         item->CurrentSpeed(), state);
}

Page* Find(oa_chrome_page_id page) {
  auto it = Pages().find(page);
  return it == Pages().end() ? nullptr : it->second.get();
}

#if BUILDFLAG(IS_WIN)
void ReturnKeyboardToPage() {
  HWND active = ::GetActiveWindow();
  bool hidden_window_active = false;
  for (auto& [profile, host] : Hosts()) {
    if (active && host->browser() &&
        host->browser()->GetWindow()->GetNativeWindow()->GetHost()->GetAcceleratedWidget() == active) {
      hidden_window_active = true;
    }
  }
  if (!hidden_window_active) {
    return;
  }
  // The page that took the keyboard last, else any page on screen: focusing it activates the shell's window.
  HWND target = nullptr;
  if (Page* page = Find(g_focused_page); page && ::IsWindowVisible(page->native_window())) {
    target = page->native_window();
  }
  for (auto it = Pages().begin(); !target && it != Pages().end(); ++it) {
    HWND window = it->second->native_window();
    if (window && ::IsWindowVisible(window)) {
      target = window;
    }
  }
  if (target) {
    ::SetFocus(target);
  }
}
#endif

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

// Element fullscreen: the shell gives the page its window (fullscreen_changed); Chrome's window, never shown, is not
// made fullscreen for it.
bool PageFullscreen(content::WebContents* contents, bool enter) {
  Page* page = PageFor(contents);
  if (!page) {
    return false;
  }
  page->SetFullscreen(enter);
  return true;
}

int PageIsFullscreen(const content::WebContents* contents) {
  Page* page = PageFor(contents);
  return page ? (page->fullscreen() ? 1 : 0) : -1;
}

// The link under the pointer goes to the shell's status line; Chrome's window, never shown, has nowhere to show it.
bool TargetURL(content::WebContents* contents, const GURL& url) {
  Page* page = PageFor(contents);
  if (!page) {
    return false;
  }
  Notify(g_events.status_changed, page->id(), url.is_empty() ? "" : url.spec().c_str());
  return true;
}

bool IsPage(const content::WebContents* contents) {
  return PageFor(contents) != nullptr;
}

// The page whose own window `window` is.
content::WebContents* DialogPage(gfx::NativeWindow window) {
  for (const auto& [id, page] : Pages()) {
    if (window && page->dialog_window() == window) {
      return page->contents();
    }
  }
  return nullptr;
}

// window.focus() from another page, a notification's click handler focusing its page: the shell shows the page's
// tab. Without a shell that takes it, Chrome activates the tab in its hidden window, as before.
bool PageActivate(content::WebContents* contents) {
  Page* page = PageFor(contents);
  return page && ReportPageActivate(page->id());
}

// A link the page opens elsewhere than itself: the shell may open it (Peek for a Shift-click), and Chrome drops it.
bool PageOpenURL(content::WebContents* source,
                 const GURL& url,
                 WindowOpenDisposition disposition,
                 bool user_gesture) {
  Page* page = PageFor(source);
  // Same-tab requests need the transition and frame checks in HandOverThrottle first.
  return page && disposition != WindowOpenDisposition::kCurrentTab &&
         Ask(g_events.opens_elsewhere, page->id(), url.spec().c_str(), static_cast<int>(disposition), user_gesture);
}

// The page Chrome's own dialogs about `parent` show over (openarc_engine_hooks.h).
gfx::NativeWindow DialogWindow(gfx::NativeWindow parent) {
  // An extension's popup or side panel is too narrow for them, and the popup closes under them.
  constexpr gfx::Size kRoomy(440, 240);
  const auto roomy = [&](const Page& page) {
    const gfx::Size size = page.shown_size();
    return size.width() >= kRoomy.width() && size.height() >= kRoomy.height();
  };
  content::BrowserContext* profile = nullptr;
  if (parent) {
    for (const auto& [context, host] : Hosts()) {
      if (host->browser() && host->browser()->GetWindow()->GetNativeWindow() == parent) {
        profile = context;
      }
    }
    if (content::WebContents* own = DialogPage(parent)) {
      // A dialog of a page out of sight waits there for its tab.
      const Page* page = PageFor(own);
      if (roomy(*page) || page->shown_size().IsEmpty()) {
        return parent;
      }
      profile = own->GetBrowserContext();
    }
    // A window of Chrome's that shows, such as Developer Tools.
    if (!profile) {
      return parent;
    }
  }
  // A page of the profile, with room for the dialog, the one the person works in, else the largest. Any page in sight
  // is better than the hidden window, where the dialog would wait forever.
  const Page* best = nullptr;
  std::tuple<bool, bool, bool, uint64_t> best_rank;
  for (const auto& [id, page] : Pages()) {
    if (!page->contents() || page->shown_size().IsEmpty()) {
      continue;
    }
    const std::tuple rank(!profile || page->contents()->GetBrowserContext() == profile, roomy(*page),
                          id == g_focused_page, page->shown_size().Area64());
    if (!best || rank > best_rank) {
      best = page.get();
      best_rank = rank;
    }
  }
  return best ? best->dialog_window() : parent;
}

// Addresses the shell takes from a page before Chrome loads them, in any frame, as the macOS layer hands them to
// the app: a web sign-in's callback, a shared page's Add button, an app's link (which would otherwise reach
// Chrome's external protocol dialog in the hidden window).
class HandOverThrottle : public content::NavigationThrottle {
 public:
  using content::NavigationThrottle::NavigationThrottle;

  ThrottleCheckResult WillStartRequest() override {
    ThrottleCheckResult result = Check();
    if (result.action() != PROCEED) {
      return result;
    }
    // As on macOS, only a clicked link in the main frame may open in Peek. Never divert a
    // redirect, a form submission, a restore or a navigation from the address bar.
    content::NavigationHandle* handle = navigation_handle();
    const ui::PageTransition transition = handle->GetPageTransition();
    if (!handle->IsInPrimaryMainFrame() || !handle->HasUserGesture() || handle->IsPost() ||
        !ui::PageTransitionCoreTypeIs(transition, ui::PAGE_TRANSITION_LINK) ||
        (transition & (ui::PAGE_TRANSITION_FORWARD_BACK | ui::PAGE_TRANSITION_FROM_ADDRESS_BAR |
                       ui::PAGE_TRANSITION_CLIENT_REDIRECT))) {
      return PROCEED;
    }
    Page* page = PageFor(handle->GetWebContents());
    return page && Ask(g_events.opens_elsewhere, page->id(), handle->GetURL().spec().c_str(),
                       static_cast<int>(WindowOpenDisposition::kCurrentTab), true)
               ? CANCEL
               : PROCEED;
  }
  ThrottleCheckResult WillRedirectRequest() override { return Check(); }
  const char* GetNameForLogging() override { return "OpenArcHandOverThrottle"; }

 private:
  ThrottleCheckResult Check() {
    content::NavigationHandle* handle = navigation_handle();
    if (BlockSubframeShare(*handle)) {
      return CANCEL;
    }
    Page* page = PageFor(handle->GetWebContents());
    if (!page) {
      return PROCEED;
    }
    return Ask(g_events.hands_over, page->id(), handle->GetURL().spec().c_str(), handle->IsInPrimaryMainFrame())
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

std::string_view MediaTypeName(blink::mojom::ContextMenuDataMediaType type) {
  using blink::mojom::ContextMenuDataMediaType;
  switch (type) {
    case ContextMenuDataMediaType::kImage:
      return "image";
    case ContextMenuDataMediaType::kVideo:
      return "video";
    case ContextMenuDataMediaType::kAudio:
      return "audio";
    case ContextMenuDataMediaType::kCanvas:
      return "canvas";
    case ContextMenuDataMediaType::kFile:
      return "file";
    case ContextMenuDataMediaType::kPlugin:
      return "plugin";
    default:
      return "none";
  }
}

// A context menu asked for in one of OpenArc's pages: the shell shows its own from what is under the pointer.
bool PageContextMenu(content::RenderFrameHost& frame, const content::ContextMenuParams& params) {
  content::WebContents* contents = content::WebContents::FromRenderFrameHost(&frame);
  Page* page = contents ? PageFor(contents) : nullptr;
  if (!page || !g_events.context_menu) {
    return false;
  }
  base::DictValue edit;
  edit.Set("can_undo", (params.edit_flags & blink::ContextMenuDataEditFlags::kCanUndo) != 0);
  edit.Set("can_redo", (params.edit_flags & blink::ContextMenuDataEditFlags::kCanRedo) != 0);
  edit.Set("can_cut", (params.edit_flags & blink::ContextMenuDataEditFlags::kCanCut) != 0);
  edit.Set("can_copy", (params.edit_flags & blink::ContextMenuDataEditFlags::kCanCopy) != 0);
  edit.Set("can_paste", (params.edit_flags & blink::ContextMenuDataEditFlags::kCanPaste) != 0);
  edit.Set("can_delete", (params.edit_flags & blink::ContextMenuDataEditFlags::kCanDelete) != 0);
  edit.Set("can_select_all", (params.edit_flags & blink::ContextMenuDataEditFlags::kCanSelectAll) != 0);
  edit.Set("can_edit_richly", (params.edit_flags & blink::ContextMenuDataEditFlags::kCanEditRichly) != 0);
  base::ListValue suggestions;
  for (const std::u16string& suggestion : params.dictionary_suggestions) {
    suggestions.Append(suggestion);
  }
  base::DictValue menu;
  menu.Set("commands", page->OpenMenu(frame, params));
  menu.Set("x", params.x);
  menu.Set("y", params.y);
  menu.Set("link_url", params.link_url.is_valid() ? params.link_url.spec() : std::string());
  menu.Set("link_text", params.link_text);
  menu.Set("src_url", params.src_url.is_valid() ? params.src_url.spec() : std::string());
  menu.Set("has_image_contents", params.has_image_contents);
  menu.Set("media_type", MediaTypeName(params.media_type));
  menu.Set("selection_text", params.selection_text);
  menu.Set("is_editable", params.is_editable);
  menu.Set("is_password_field",
           params.form_control_type == blink::mojom::FormControlType::kInputPassword);
  menu.Set("spellcheck_enabled", params.spellcheck_enabled);
  menu.Set("edit_flags", std::move(edit));
  menu.Set("misspelled_word", params.misspelled_word);
  menu.Set("dictionary_suggestions", std::move(suggestions));
  menu.Set("frame_url", params.frame_url.is_valid() ? params.frame_url.spec() : std::string());
  menu.Set("page_url", params.page_url.is_valid() ? params.page_url.spec() : std::string());
  std::optional<std::string> json = base::WriteJson(menu);
  if (!json) {
    return false;
  }
  Notify(g_events.context_menu, page->id(), json->c_str());
  return true;
}

// A page's JavaScript dialog, shown by the shell (page_dialog) while Chrome's tab-modal dialog manager keeps its
// order, its foremost rule and its callbacks.
class ShellDialog;
uint64_t g_next_dialog_id = 0;

std::map<uint64_t, base::WeakPtr<ShellDialog>>& Dialogs() {
  static base::NoDestructor<std::map<uint64_t, base::WeakPtr<ShellDialog>>> dialogs;
  return *dialogs;
}

class ShellDialog : public javascript_dialogs::TabModalDialogView {
 public:
  ShellDialog(oa_chrome_page_id page,
              content::JavaScriptDialogManager::DialogClosedCallback callback,
              base::OnceClosure closed)
      : page_(page), id_(++g_next_dialog_id), callback_(std::move(callback)), closed_(std::move(closed)) {
    Dialogs()[id_] = weak_factory_.GetWeakPtr();
  }
  ShellDialog(const ShellDialog&) = delete;
  ShellDialog& operator=(const ShellDialog&) = delete;
  ~ShellDialog() override { Dialogs().erase(id_); }

  uint64_t id() const { return id_; }
  oa_chrome_page_id page() const { return page_; }
  base::WeakPtr<ShellDialog> GetWeakPtr() { return weak_factory_.GetWeakPtr(); }

  // The shell's answer: the page gets it and the dialog goes, as Chrome's own dialog's buttons answer. The manager
  // takes the answer only while its view is alive, so the view goes after it.
  void Answer(bool accept, const std::u16string& text) {
    if (callback_) {
      std::move(callback_).Run(accept, accept ? text : std::u16string());
    }
    delete this;
  }

  // javascript_dialogs::TabModalDialogView:
  void CloseDialogWithoutCallback() override {
    Notify(g_events.page_dialog_closed, page_, id_);
    delete this;
  }
  std::u16string GetUserInput() override { return input_; }

 private:
  const oa_chrome_page_id page_;
  const uint64_t id_;
  content::JavaScriptDialogManager::DialogClosedCallback callback_;
  // Chrome's own dialog runs it when its window closes unanswered, which the shell's never does.
  base::OnceClosure closed_;
  std::u16string input_;
  base::WeakPtrFactory<ShellDialog> weak_factory_{this};
};

base::WeakPtr<javascript_dialogs::TabModalDialogView> PageDialog(
    content::WebContents* contents,
    content::WebContents* alerting_contents,
    content::JavaScriptDialogType type,
    const std::u16string& message,
    const std::u16string& default_prompt,
    content::JavaScriptDialogManager::DialogClosedCallback& callback,
    base::OnceClosure& closed_callback) {
  Page* page = PageFor(contents);
  if (!page || !g_events.page_dialog) {
    return nullptr;
  }
  const int kind = type == content::JAVASCRIPT_DIALOG_TYPE_CONFIRM  ? OA_CHROME_DIALOG_CONFIRM
                   : type == content::JAVASCRIPT_DIALOG_TYPE_PROMPT ? OA_CHROME_DIALOG_PROMPT
                                                                     : OA_CHROME_DIALOG_ALERT;
  const content::WebContents* asking = alerting_contents ? alerting_contents : contents;
  const std::string origin = asking->GetLastCommittedURL().DeprecatedGetOriginAsURL().spec();
  auto* dialog = new ShellDialog(page->id(), std::move(callback), std::move(closed_callback));
  Notify(g_events.page_dialog, page->id(), dialog->id(), kind, origin.c_str(), base::UTF16ToUTF8(message).c_str(),
         base::UTF16ToUTF8(default_prompt).c_str());
  return dialog->GetWeakPtr();
}

// Beforeunload dialogs the shell shows: no tab-modal manager owns them, so they go with their page.
std::set<uint64_t>& StandaloneDialogs() {
  static base::NoDestructor<std::set<uint64_t>> dialogs;
  return *dialogs;
}

void CloseStandaloneDialogs(oa_chrome_page_id page) {
  std::vector<base::WeakPtr<ShellDialog>> closing;
  for (auto it = StandaloneDialogs().begin(); it != StandaloneDialogs().end();) {
    auto found = Dialogs().find(*it);
    if (found == Dialogs().end() || !found->second) {
      it = StandaloneDialogs().erase(it);
    } else if (found->second->page() == page) {
      closing.push_back(found->second);
      it = StandaloneDialogs().erase(it);
    } else {
      ++it;
    }
  }
  for (const base::WeakPtr<ShellDialog>& dialog : closing) {
    if (dialog) {
      dialog->CloseDialogWithoutCallback();
    }
  }
}

// A page's beforeunload asks before it reloads or leaves: the shell shows it (page_dialog), as Chrome's app-modal
// dialog would over its hidden window.
bool PageBeforeUnloadDialog(content::WebContents* contents,
                            bool is_reload,
                            content::JavaScriptDialogManager::DialogClosedCallback& callback) {
  Page* page = PageFor(contents);
  if (!page || !g_events.page_dialog) {
    return false;
  }
  auto* dialog = new ShellDialog(page->id(), std::move(callback), base::OnceClosure());
  StandaloneDialogs().insert(dialog->id());
  const std::string origin = contents->GetLastCommittedURL().DeprecatedGetOriginAsURL().spec();
  Notify(g_events.page_dialog, page->id(), dialog->id(), static_cast<int>(OA_CHROME_DIALOG_BEFORE_UNLOAD),
         origin.c_str(), is_reload ? "reload" : "leave", "");
  return true;
}

// HTTP sign-in prompts of OpenArc's pages, which the shell shows (page_dialog) and answers (page_login_answer).
struct LoginPrompt {
  oa_chrome_page_id page;
  PageLoginAnswer answer;
};

std::map<uint64_t, LoginPrompt>& LoginPrompts() {
  static base::NoDestructor<std::map<uint64_t, LoginPrompt>> prompts;
  return *prompts;
}

uint64_t PageLoginPrompt(content::WebContents* contents,
                         const std::u16string& authority,
                         const std::u16string& explanation,
                         PageLoginAnswer answer) {
  Page* page = PageFor(contents);
  if (!page || !g_events.page_dialog) {
    return 0;
  }
  const uint64_t id = ++g_next_dialog_id;
  LoginPrompts()[id] = LoginPrompt{page->id(), std::move(answer)};
  Notify(g_events.page_dialog, page->id(), id, static_cast<int>(OA_CHROME_DIALOG_SIGN_IN),
         base::UTF16ToUTF8(authority).c_str(), base::UTF16ToUTF8(explanation).c_str(), "");
  return id;
}

// Chrome closed the prompt (answered, or withdrawn by a navigation or another tab's sign-in).
void PageLoginClosed(uint64_t prompt) {
  auto it = LoginPrompts().find(prompt);
  if (it == LoginPrompts().end()) {
    return;
  }
  const oa_chrome_page_id page = it->second.page;
  LoginPrompts().erase(it);
  Notify(g_events.page_dialog_closed, page, prompt);
}

// Camera and microphone use of OpenArc's pages, for the tab's capture indicator, as the macOS layer reports it.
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


// What a script's value reads as for the shell: a string as it is, numbers and booleans written out.
std::optional<std::string> TextOfValue(const base::Value& value) {
  if (value.is_string()) {
    return value.GetString();
  }
  if (value.is_bool()) {
    return value.GetBool() ? "true" : "false";
  }
  if (value.is_int()) {
    return base::NumberToString(value.GetInt());
  }
  if (value.is_double()) {
    return base::NumberToString(value.GetDouble());
  }
  return std::nullopt;
}

DISABLE_CFI_ICALL void RunEvaluated(void (*done)(void*, const char*), void* context, const char* result) {
  done(context, result);
}

// The site settings' names for Chrome's content settings, as the macOS layer names them.
std::optional<ContentSettingsType> ContentSettingsTypeOfKind(std::string_view kind) {
  static constexpr std::pair<std::string_view, ContentSettingsType> kKinds[] = {
      {"location", ContentSettingsType::GEOLOCATION},
      {"notifications", ContentSettingsType::NOTIFICATIONS},
      {"clipboard", ContentSettingsType::CLIPBOARD_READ_WRITE},
      {"popups", ContentSettingsType::POPUPS},
      {"sound", ContentSettingsType::SOUND},
      {"automaticDownloads", ContentSettingsType::AUTOMATIC_DOWNLOADS},
      {"midi", ContentSettingsType::MIDI_SYSEX},
      {"windowManagement", ContentSettingsType::WINDOW_MANAGEMENT},
      {"localFonts", ContentSettingsType::LOCAL_FONTS},
      {"idleDetection", ContentSettingsType::IDLE_DETECTION},
      {"autoPictureInPicture", ContentSettingsType::AUTO_PICTURE_IN_PICTURE},
      // Chrome remembers the camera and microphone answers of the shell's prompts itself (ShellPermissionPrompt).
      {"camera", ContentSettingsType::MEDIASTREAM_CAMERA},
      {"microphone", ContentSettingsType::MEDIASTREAM_MIC},
      {"javascript", ContentSettingsType::JAVASCRIPT},
      {"cookies", ContentSettingsType::COOKIES},
  };
  for (const auto& [name, type] : kKinds) {
    if (name == kind) {
      return type;
    }
  }
  return std::nullopt;
}

// Downloads `url` as the page's frame would, with the page as referrer, into the download folder.
void DownloadFromFrame(content::RenderFrameHost* frame, const GURL& url) {
  if (!frame || !url.is_valid()) {
    return;
  }
  net::NetworkTrafficAnnotationTag annotation = net::DefineNetworkTrafficAnnotation("openarc_context_menu_save", R"(
      semantics {
        sender: "OpenArc context menu"
        description: "Saves a link or picture of the page to the download folder."
        trigger: "The user chooses Save Link or Save Image in the page's context menu."
        data: "None."
        destination: WEBSITE
      }
      policy {
        cookies_allowed: YES
        cookies_store: "user"
        setting: "This feature cannot be disabled by settings."
        policy_exception_justification: "Not implemented."
      })");
  std::unique_ptr<download::DownloadUrlParameters> parameters =
      frame->CreateDownloadUrlParameters(url, annotation);
  // The network service refuses a request whose referrer says more than its policy allows, such as an https page's
  // address to an http one.
  content::Referrer page{frame->GetLastCommittedURL(), network::mojom::ReferrerPolicy::kStrictOriginWhenCrossOrigin};
  if (url.SchemeIsHTTPOrHTTPS()) {
    page = content::Referrer::SanitizeForRequest(url, page);
  }
  parameters->set_referrer(page.url);
  parameters->set_referrer_policy(content::Referrer::ReferrerPolicyForUrlRequest(page.policy));
  parameters->set_download_source(download::DownloadSource::CONTEXT_MENU);
  frame->GetBrowserContext()->GetDownloadManager()->DownloadUrl(std::move(parameters));
}

// The side the shell docks Developer Tools at (page_context_command's devtools_dock_side): 0 right, 1 bottom, 2 left,
// 3 a window of their own.
int g_devtools_dock_side = 0;

// The frontend's dock controller puts its close button in the main toolbar once its UI is up, which can be after
// the load Chrome reports: the script waits for the root view (the controller can't be made before the frontend's
// strings are), up to 10 s. A script run this way has no address of its own, so the module's is the page's. As the
// macOS layer shows it (chrome_page.mm).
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

// Chrome is about to show the Developer Tools window of one of the shell's pages (devtools-undocked.patch): the shell
// docks it beside the page before it is on screen.
void DevToolsWillShow(content::WebContents* inspected, BrowserWindowInterface* devtools) {
  Page* page = PageFor(inspected);
  if (!page || !devtools || !devtools->GetWindow()) {
    return;
  }
  gfx::NativeWindow window = devtools->GetWindow()->GetNativeWindow();
  aura::WindowTreeHost* host = window ? window->GetHost() : nullptr;
  if (!host) {
    return;
  }
#if BUILDFLAG(IS_WIN)
  const uint64_t handle = reinterpret_cast<uintptr_t>(host->GetAcceleratedWidget());
#else
  const uint64_t handle = static_cast<uint64_t>(host->GetAcceleratedWidget());
#endif
  ReportDevToolsWillShow(page->id(), handle);
}

// Tools the shell docks show their frontend's close button, as Chrome's docked tools do; the frontend, which never
// docks itself, hides it otherwise.
void DevToolsLoaded(content::WebContents* inspected, content::WebContents* frontend) {
  if (frontend && PageFor(inspected) && g_devtools_dock_side != 3) {
    ShowDevToolsCloseButton(frontend, true);
  }
}

// The side the shell docks Developer Tools at now (page_context_command's devtools_dock_side).
void SetDevToolsDockSide(int side) {
  g_devtools_dock_side = side;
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

// The page's Developer Tools open, or close when they are, in a window of their own (devtools-undocked.patch).
void ToggleDevTools(content::WebContents* contents) {
  DevToolsWindow* open = DevToolsWindow::GetInstanceForInspectedWebContents(contents);
  if (!open) {
    DevToolsWindow::OpenDevToolsWindow(contents, DevToolsToggleAction::Show(),
                                       DevToolsOpenedByAction::kMainMenuOrMainShortcut);
    return;
  }
  GlobalBrowserCollection::GetInstance()->ForEach([open](BrowserWindowInterface* browser) {
    if (browser->GetType() != BrowserWindowInterface::Type::TYPE_DEVTOOLS ||
        DevToolsWindow::AsDevToolsWindow(browser) != open) {
      return true;
    }
    browser->GetWindow()->Close();
    return false;
  });
}

}  // namespace

void SetProfile(Profile* profile) {
  g_profile = profile;
  g_devtools_will_show = &DevToolsWillShow;
  g_devtools_loaded = &DevToolsLoaded;
  g_key_event = &KeyEvent;
  g_page_fullscreen = &PageFullscreen;
  g_page_is_fullscreen = &PageIsFullscreen;
  g_target_url = &TargetURL;
  g_is_page = &IsPage;
  g_downloads_ui_off = true;
  g_extension_panel = [](content::WebContents* contents, const GURL& url, bool open, bool contextual) {
    auto* page = PageFor(contents);
    const auto& events = MoreEvents();
    if (!page || !events.extension_panel) {
      return false;
    }
    events.extension_panel(events.context, page->id(), url.spec().c_str(), open, contextual);
    return true;
  };
  g_page_open_url = &PageOpenURL;
  g_navigation_throttles = &NavigationThrottles;
  g_page_context_menu = &PageContextMenu;
  g_page_dialog = &PageDialog;
  g_page_before_unload_dialog = &PageBeforeUnloadDialog;
  g_page_login_prompt = &PageLoginPrompt;
  g_page_login_closed = &PageLoginClosed;
  g_page_activate = &PageActivate;
  g_dialog_window = &DialogWindow;
  g_dialog_page = &DialogPage;
  g_url_loader_factory = &ProxyURLLoaderFactory;
  CaptureWatch::Start();
  g_permission_prompt = &PagePermissionPrompt;
  g_password_submitted = &PasswordSubmitted;
  g_password_form_found = &PasswordFormFound;
  Downloads().Watch(profile);
}

Profile* ProfileAt(const char* profile_path) {
  if (!profile_path || !*profile_path) {
    return g_profile;
  }
  if (!g_browser_process || !g_browser_process->profile_manager()) {
    return nullptr;
  }
  ProfileManager* profiles = g_browser_process->profile_manager();
  const base::FilePath directory = base::FilePath::FromUTF8Unsafe(profile_path);
  if (Profile* loaded = profiles->GetProfileByPath(directory)) {
    return loaded;
  }
  return profiles->GetProfile(directory);
}

void ReportCapture(content::WebContents* contents) {
  if (Page* page = PageFor(contents)) {
    auto indicator = MediaCaptureDevicesDispatcher::GetInstance()->GetMediaStreamCaptureIndicator();
    Notify(g_events.capture_changed, page->id(), IsSharingDisplay(contents) || indicator->IsCapturingVideo(contents),
           indicator->IsCapturingAudio(contents));
  }
}

oa_chrome_page_id PageIdOf(const content::WebContents* contents) {
  Page* page = contents ? PageFor(contents) : nullptr;
  return page ? page->id() : 0;
}

content::WebContents* ContentsOf(oa_chrome_page_id page) {
  Page* found = Find(page);
  return found ? found->contents() : nullptr;
}

oa_chrome_page_id NotificationPage(Profile* profile, const GURL& document_url, const GURL& origin) {
  oa_chrome_page_id same_site = 0;
  for (const auto& [id, page] : Pages()) {
    content::WebContents* contents = page->contents();
    if (!contents || contents->GetBrowserContext() != profile) {
      continue;
    }
    const GURL& url = contents->GetLastCommittedURL();
    if (document_url.is_valid() && url == document_url) {
      return id;
    }
    if (!same_site && url.DeprecatedGetOriginAsURL() == origin.DeprecatedGetOriginAsURL()) {
      same_site = id;
    }
  }
  return same_site;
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

void AcceptInsecureDownload(uint32_t download) {
  Downloads().Accept(download);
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
  // Compare the frame's current security origin, including the effective port.
  // A sandboxed frame with an opaque origin cannot receive a stored sign-in.
  const GURL approved(url_prefix);
  if (!approved.is_valid() || !approved.SchemeIsHTTPOrHTTPS() ||
      !frame->GetLastCommittedURL().SchemeIsHTTPOrHTTPS() ||
      frame->GetLastCommittedOrigin() != url::Origin::Create(approved)) {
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

int64_t RendererProcessID(oa_chrome_page_id page) {
  Page* found = Find(page);
  content::WebContents* contents = found ? found->contents() : nullptr;
  if (!contents) {
    return 0;
  }
  content::RenderProcessHost* process = contents->GetPrimaryMainFrame()->GetProcess();
  const int64_t pid =
      process && process->GetProcess().IsValid() ? static_cast<int64_t>(process->GetProcess().Pid()) : 0;
  return pid;
}

void ExitPageFullscreen(oa_chrome_page_id page) {
  if (Page* found = Find(page)) {
    found->ExitFullscreen();
  }
}

void ControlMedia(oa_chrome_page_id page, const char* action) {
  Page* found = Find(page);
  content::MediaSession* session =
      found && found->contents() ? content::MediaSession::Get(found->contents()) : nullptr;
  if (!session || !action) {
    return;
  }
  const std::string_view name = action;
  if (name == "play") {
    session->Resume(content::MediaSession::SuspendType::kUI);
  } else if (name == "pause") {
    session->Suspend(content::MediaSession::SuspendType::kUI);
  } else if (name == "previoustrack") {
    session->PreviousTrack();
  } else if (name == "nexttrack") {
    session->NextTrack();
  }
}

void SetMediaVolume(oa_chrome_page_id page, double volume) {
  Page* found = Find(page);
  if (!found || !found->contents()) {
    return;
  }
  const std::string script = "document.querySelectorAll('audio,video').forEach(function(m){m.volume=" +
                             base::NumberToString(std::clamp(volume, 0.0, 1.0)) + ";})";
  found->contents()->GetPrimaryMainFrame()->ExecuteJavaScriptForTests(
      base::UTF8ToUTF16(script), base::NullCallback(), content::ISOLATED_WORLD_ID_GLOBAL);
}

void SetPictureInPicture(oa_chrome_page_id page, bool active) {
  Page* found = Find(page);
  if (!found || !found->contents()) {
    return;
  }
  // The request needs a user gesture, which a tab switch is.
  found->contents()->GetPrimaryMainFrame()->ExecuteJavaScriptWithUserGestureForTests(
      active ? u"(function(){if(document.pictureInPictureElement)return;"
               u"var v=Array.from(document.querySelectorAll('video')).find(function(e){"
               u"return !e.paused&&!e.ended&&e.readyState>2&&!e.disablePictureInPicture;});"
               u"if(v)v.requestPictureInPicture().catch(function(){});})()"
             : u"(function(){if(document.pictureInPictureElement)"
               u"document.exitPictureInPicture().catch(function(){});})()",
      base::NullCallback(), content::ISOLATED_WORLD_ID_GLOBAL);
}

void EvaluateInPage(oa_chrome_page_id page,
                    const char* script,
                    void (*done)(void* context, const char* result),
                    void* context) {
  Page* found = Find(page);
  if (!found || !found->contents() || !script) {
    if (done) {
      Later(base::BindOnce(&RunEvaluated, done, context, nullptr));
    }
    return;
  }
  found->contents()->GetPrimaryMainFrame()->ExecuteJavaScriptForTests(
      base::UTF8ToUTF16(script),
      base::BindOnce(
          [](void (*done)(void*, const char*), void* context, base::Value value) {
            if (!done) {
              return;
            }
            std::optional<std::string> text = TextOfValue(value);
            RunEvaluated(done, context, text ? text->c_str() : nullptr);
          },
          done, context),
      content::ISOLATED_WORLD_ID_GLOBAL);
}

void ContextCommand(oa_chrome_page_id page, const char* command, const char* argument, int x, int y) {
  if (command && std::string_view(command) == "devtools_dock_side") {
    int side = 0;
    if (argument && base::StringToInt(argument, &side)) {
      SetDevToolsDockSide(side);
    }
    return;
  }
  // The command bar runs an extension's named command: `argument` is the profile's path, the extension's id and the
  // command's name, a line each.
  if (command && std::string_view(command) == "extension_command") {
    std::vector<std::string> parts =
        base::SplitString(argument ? argument : "", "\n", base::KEEP_WHITESPACE, base::SPLIT_WANT_ALL);
    if (parts.size() == 3) {
      RunExtensionCommand(parts[0].c_str(), parts[1].c_str(), parts[2].c_str());
    }
    return;
  }
  Page* found = Find(page);
  content::WebContents* contents = found ? found->contents() : nullptr;
  if (!contents || !command) {
    return;
  }
  const std::string_view name = command;
  const std::string text = argument ? argument : "";
  content::RenderFrameHost* frame = found->ContextMenuFrame();
  if (name == "menu_item") {
    found->ChooseMenuItem(text);
  } else if (name == "inspect") {
    if (frame) {
      DevToolsWindow::InspectElement(frame, x, y);
    }
  } else if (name == "cast") {
    // Chrome's Cast dialog, over the page (patches/cast-dialog.patch).
    if (auto* cast = media_router::MediaRouterDialogController::GetOrCreateForWebContents(contents)) {
      cast->ShowMediaRouterDialog(media_router::MediaRouterDialogActivationLocation::OVERFLOW_MENU);
    }
  } else if (name == "copy_image") {
    if (frame) {
      frame->CopyImageAt(x, y);
    }
  } else if (name == "save_image" || name == "save_link") {
    DownloadFromFrame(frame, GURL(text));
  } else if (name == "undo") {
    contents->Undo();
  } else if (name == "redo") {
    contents->Redo();
  } else if (name == "cut") {
    contents->Cut();
  } else if (name == "copy") {
    contents->Copy();
  } else if (name == "paste") {
    contents->Paste();
  } else if (name == "paste_plain") {
    contents->PasteAndMatchStyle();
  } else if (name == "delete") {
    contents->Delete();
  } else if (name == "select_all") {
    contents->SelectAll();
  } else if (name == "replace_misspelling") {
    contents->ReplaceMisspelling(base::UTF8ToUTF16(text));
  } else if (name == "add_to_dictionary") {
#if BUILDFLAG(ENABLE_SPELLCHECK)
    if (SpellcheckService* spellcheck = SpellcheckServiceFactory::GetForContext(contents->GetBrowserContext())) {
      spellcheck->GetCustomDictionary()->AddWord(text);
    }
#endif
  } else if (name == "devtools") {
    ToggleDevTools(contents);
  }
}

void DownloadPageImage(oa_chrome_page_id page,
                       const char* address,
                       void (*done)(void*, const uint8_t*, size_t),
                       void* context) {
  Page* found = Find(page);
  const GURL url(address ? address : "");
  if (!found || !found->contents() || !url.is_valid()) {
    CallShell(done, context, nullptr, 0);
    return;
  }
  found->contents()->DownloadImage(
      url, /*is_favicon=*/false, gfx::Size(), /*max_bitmap_size=*/0, /*bypass_cache=*/false,
      base::BindOnce(
          [](void (*done)(void*, const uint8_t*, size_t), void* context, int, int, const GURL&,
             const std::vector<SkBitmap>& bitmaps, const std::vector<gfx::Size>&) {
            if (!bitmaps.empty()) {
              auto png = gfx::PNGCodec::EncodeBGRASkBitmap(bitmaps.front(), /*discard_transparency=*/false);
              if (png) {
                CallShell(done, context, png->data(), png->size());
                return;
              }
            }
            CallShell(done, context, nullptr, 0);
          },
          done, context));
}

bool SavePage(oa_chrome_page_id page, const char* path, int format) {
  Page* found = Find(page);
  if (!found || !found->contents() || !path || !*path) {
    return false;
  }
  const base::FilePath file = base::FilePath::FromUTF8Unsafe(path);
  const content::SavePageType type = format == 1   ? content::SAVE_PAGE_TYPE_AS_MHTML
                                     : format == 2 ? content::SAVE_PAGE_TYPE_AS_ONLY_HTML
                                                   : content::SAVE_PAGE_TYPE_AS_COMPLETE_HTML;
  // A complete page keeps its files in "<name>_files" beside it, as Chrome names the folder.
  const base::FilePath files =
      file.DirName().Append(file.BaseName().RemoveExtension().value() + FILE_PATH_LITERAL("_files"));
  return found->contents()->SavePage(file, files, type);
}

double ZoomLevel(oa_chrome_page_id page) {
  Page* found = Find(page);
  return found && found->contents() ? zoom::ZoomController::GetZoomLevelForWebContents(found->contents()) : 0;
}

void SetZoomLevel(oa_chrome_page_id page, double level) {
  Page* found = Find(page);
  if (auto* zoom = found && found->contents() ? zoom::ZoomController::FromWebContents(found->contents()) : nullptr) {
    zoom->SetZoomLevel(level);
  }
}

int PageContentSetting(oa_chrome_page_id page, const char* url, const char* kind) {
  Page* found = Find(page);
  std::optional<ContentSettingsType> type = kind ? ContentSettingsTypeOfKind(kind) : std::nullopt;
  HostContentSettingsMap* map = found && found->contents() ? HostContentSettingsMapFactory::GetForProfile(
                                                                 found->contents()->GetBrowserContext())
                                                           : nullptr;
  if (!type || !map) {
    return -1;
  }
  if (!url || !*url) {
    return map->GetDefaultContentSetting(*type);
  }
  const GURL address(url);
  return address.is_valid() ? map->GetContentSetting(address, address, *type) : CONTENT_SETTING_DEFAULT;
}

void SetPageContentSetting(oa_chrome_page_id page, const char* url, const char* kind, int value) {
  Page* found = Find(page);
  std::optional<ContentSettingsType> type = kind ? ContentSettingsTypeOfKind(kind) : std::nullopt;
  HostContentSettingsMap* map = found && found->contents() ? HostContentSettingsMapFactory::GetForProfile(
                                                                 found->contents()->GetBrowserContext())
                                                           : nullptr;
  if (!type || !map || value < CONTENT_SETTING_DEFAULT || value >= CONTENT_SETTING_NUM_SETTINGS) {
    return;
  }
  const auto setting = static_cast<ContentSetting>(value);
  if (!url || !*url) {
    map->SetDefaultContentSetting(*type, setting);
    return;
  }
  const GURL address(url);
  if (address.is_valid()) {
    map->SetContentSettingDefaultScope(address, address, *type, setting);
  }
}

void AnswerDialog(uint64_t dialog, bool accept, const char* text) {
  auto it = Dialogs().find(dialog);
  if (it == Dialogs().end() || !it->second) {
    // A sign-in prompt answered as a dialog has no credentials: it is cancelled.
    if (LoginPrompts().count(dialog)) {
      AnswerLogin(dialog, nullptr, nullptr);
    }
    return;
  }
  // In a task of its own, never inside Chrome's call that showed it.
  base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
      FROM_HERE, base::BindOnce(&ShellDialog::Answer, it->second, accept, base::UTF8ToUTF16(text ? text : "")));
}

void AnswerLogin(uint64_t dialog, const char* username, const char* password) {
  auto it = LoginPrompts().find(dialog);
  if (it == LoginPrompts().end()) {
    return;
  }
  PageLoginAnswer answer = std::move(it->second.answer);
  LoginPrompts().erase(it);
  std::optional<std::u16string> name;
  if (username) {
    name = base::UTF8ToUTF16(username);
  }
  // In a task of its own, never inside Chrome's call that showed it.
  base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
      FROM_HERE, base::BindOnce(std::move(answer), std::move(name), base::UTF8ToUTF16(password ? password : "")));
}

void PrintPage(oa_chrome_page_id page) {
#if BUILDFLAG(ENABLE_PRINTING) && BUILDFLAG(ENABLE_BASIC_PRINT_DIALOG)
  if (Page* found = Find(page); found && found->contents()) {
    printing::StartBasicPrint(found->contents());
  }
#endif
}

void SetEvents(const oa_chrome_events* events) {
  g_events = events ? *events : oa_chrome_events{};
}

void ReserveKey(int windows_key_code, uint32_t modifiers, uint32_t id) {
  ReservedKeys().push_back({windows_key_code, modifiers, id});
}

void ClearReservedKeys() {
  ReservedKeys().clear();
}

namespace {

// An off-the-record profile lives while a page of its does, as Chrome's incognito profile lives while one of its
// windows does: once the last one goes, its hidden window closes, and Chrome destroys the profile with its cookies,
// storage and cache (as the macOS layer's ReleaseIdlePrivateHost).
void ReleaseIdlePrivateHost(base::WeakPtr<Profile> profile) {
  if (!profile || !profile->IsOffTheRecord() || g_quitting || browser_shutdown::IsTryingToQuit() ||
      browser_shutdown::HasShutdownStarted()) {
    return;
  }
  for (const auto& [contents, page] : PagesByContents()) {
    if (page && page->contents() && page->contents()->GetBrowserContext() == profile.get()) {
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

oa_chrome_page_id CreatePageWith(Profile* profile, uint64_t parent, int width, int height, const char* url,
                                 bool hidden) {
  if (!profile || g_quitting || (!parent && !OffscreenPages())) {
    return 0;
  }
  // Downloads of every profile's pages are reported and go to the shell's folder.
  Downloads().Watch(profile);
  PageHost* host = HostFor(profile);
  if (!host) {
    return 0;
  }
  // The page starts hidden and counts as shown once its widget shows: Chromium otherwise counts a page as on
  // screen until it has been shown once.
  content::WebContents::CreateParams params(profile);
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

}  // namespace

oa_chrome_page_id CreatePage(uint64_t parent, int width, int height, const char* url, bool hidden) {
  return CreatePageWith(g_profile, parent, width, height, url, hidden);
}

oa_chrome_page_id CreatePageInProfile(uint64_t parent,
                                      int width,
                                      int height,
                                      const char* url,
                                      bool hidden,
                                      const char* profile_path,
                                      bool off_the_record) {
  if (g_quitting) {
    return 0;
  }
  Profile* profile = ProfileAt(profile_path);
  if (profile && off_the_record) {
    profile = profile->GetPrimaryOTRProfile(/*create_if_needed=*/true);
  }
  return CreatePageWith(profile, parent, width, height, url, hidden);
}

bool AttachPage(oa_chrome_page_id page, uint64_t parent, int width, int height, bool hidden) {
  Page* found = Find(page);
  if (!found || (!parent && !OffscreenPages())) {
    return false;
  }
  found->Attach(ParentWidget(parent), gfx::Size(width, height), hidden);
  return true;
}

#if BUILDFLAG(IS_LINUX)
void SetClipboardSink(void (*sink)(const char*)) {
  if (OffscreenPages()) {
    PageClipboard::Get().SetSink(sink);
  }
}

void PageScale(oa_chrome_page_id page, float scale) {
  if (Page* found = Find(page)) {
    found->SetPageScale(scale);
  }
}

void PageSetOccluded(oa_chrome_page_id page, bool occluded) {
  auto* contents = OffscreenPages() ? ContentsOf(page) : nullptr;
  if (!contents) {
    return;
  }
  // A covered window does not switch tabs. In particular, a delayed frame
  // callback must never unhide a tab that has since gone into the background.
  const auto visibility = contents->GetVisibility();
  if (occluded && visibility == content::Visibility::VISIBLE) {
    contents->WasOccluded();
  } else if (!occluded && visibility == content::Visibility::OCCLUDED) {
    contents->WasShown();
  }
}

uint64_t PageFrameSerial(oa_chrome_page_id page) {
  Page* found = OffscreenPages() ? Find(page) : nullptr;
  return found ? found->FrameSerial() : 0;
}

void PageFrame(oa_chrome_page_id page, void (*done)(void*, const uint8_t*, int, int, int), void* context) {
  auto* contents = OffscreenPages() ? ContentsOf(page) : nullptr;
  auto* view = contents ? contents->GetRenderWidgetHostView() : nullptr;
  auto* manager = view ? content::GetHostFrameSinkManager() : nullptr;
  if (!view || !view->IsShowing() || !manager || !manager->CanRequestCopyOfOutput()) {
    CallShell(done, context, nullptr, 0, 0, 0);
    return;
  }
  auto deliver = base::BindOnce(
      [](decltype(done) done, void* context, const SkBitmap& bitmap) {
        if (bitmap.drawsNothing()) {
          CallShell(done, context, nullptr, 0, 0, 0);
          return;
        }
        const SkBitmap* frame = &bitmap;
        SkBitmap converted;
        if (bitmap.colorType() != kBGRA_8888_SkColorType || bitmap.alphaType() == kUnpremul_SkAlphaType) {
          if (!converted.tryAllocPixels(SkImageInfo::Make(bitmap.width(), bitmap.height(), kBGRA_8888_SkColorType,
                                                          kPremul_SkAlphaType)) ||
              !bitmap.readPixels(converted.pixmap())) {
            CallShell(done, context, nullptr, 0, 0, 0);
            return;
          }
          frame = &converted;
        }
        CallShell(done, context, static_cast<const uint8_t*>(frame->getPixels()), frame->width(), frame->height(),
                  base::checked_cast<int>(frame->rowBytes()));
      },
      done, context);
  if (Page* found = Find(page); found->Dialog()) {
    found->CopyWithDialog(std::move(deliver));
    return;
  }
  // The copy can complete off the UI thread, including after a page has closed.
  auto complete = base::BindOnce(
      [](decltype(deliver) deliver, const content::CopyFromSurfaceResult& result) {
        std::move(deliver).Run(result ? result->bitmap : SkBitmap());
      },
      std::move(deliver));
  view->CopyFromSurface({}, {}, base::Milliseconds(250), base::BindPostTaskToCurrentDefault(std::move(complete)));
}

void PageInput(oa_chrome_page_id page, int kind, float x, float y, float dx, float dy, int button,
               int clicks, int modifiers, int key_code, const char* text) {
  auto* contents = OffscreenPages() ? ContentsOf(page) : nullptr;
  auto* view = contents ? contents->GetRenderWidgetHostView() : nullptr;
  if (!view || !view->IsShowing() || !view->GetNativeView()) {
    return;
  }
  auto* host = view->GetNativeView()->GetHost();
  if (!host) {
    return;
  }
  if (kind == 8) {
    PageClipboard::Get().Import(text);
    return;
  }
  int flags = 0;
  if (modifiers & OA_CHROME_KEY_SHIFT) flags |= ui::EF_SHIFT_DOWN;
  if (modifiers & OA_CHROME_KEY_CONTROL) flags |= ui::EF_CONTROL_DOWN;
  if (modifiers & OA_CHROME_KEY_ALT) flags |= ui::EF_ALT_DOWN;
  if (modifiers & OA_CHROME_KEY_COMMAND) flags |= ui::EF_COMMAND_DOWN;
  const base::TimeTicks now = base::TimeTicks::Now();
  if (kind >= 5 && kind <= 7) {
    const auto value = text ? base::UTF8ToUTF16(text) : std::u16string();
    if (kind == 7 || (kind == 5 && value.size() > 1)) {
      // A dialog's own field, while one is over the page.
      auto* client = Find(page)->Dialog() ? host->GetInputMethod()->GetTextInputClient() : view->GetTextInputClient();
      if (client && !value.empty() && client->GetTextInputType() != ui::TEXT_INPUT_TYPE_NONE) {
        client->InsertText(value, ui::TextInputClient::InsertTextCursorBehavior::kMoveCursorAfterText);
      }
      return;
    }
    ui::KeyEvent event(kind == 5 ? ui::EventType::kKeyPressed : ui::EventType::kKeyReleased,
                       static_cast<ui::KeyboardCode>(key_code), flags, now);
    if (value.size() == 1) {
      event.set_character(value.front());
    }
    host->SendEventToSink(&event);
    return;
  }
  // CopyFromSurface composites HTML form popups. Their Aura roots need
  // their own input, just as they would receive from a window manager.
  const float scale = view->GetDeviceScaleFactor();
  gfx::PointF point(x / scale, y / scale);
  for (auto* popup : contents->GetPopupWidgets()) {
    if (!popup->IsShowing() || !popup->GetNativeView()) {
      continue;
    }
    auto* popup_host = popup->GetNativeView()->GetHost();
    if (!popup_host || popup_host == host) {
      continue;
    }
    const gfx::Rect bounds = popup->GetViewBounds();
    const auto offset = view->GetViewBounds().origin() - bounds.origin();
    gfx::PointF local(point.x() + offset.x(), point.y() + offset.y());
    if (local.x() >= 0 && local.y() >= 0 && local.x() < bounds.width() && local.y() < bounds.height()) {
      point = local;
      host = popup_host;
      break;
    }
  }
  // The event sink expects host pixels and converts them back into DIPs.
  point.Scale(host->device_scale_factor());
  if (kind == 4) {
    const gfx::Vector2d delta(base::ClampRound(dx / scale), base::ClampRound(dy / scale));
    ui::MouseWheelEvent event(delta, point, point, now, flags, 0);
    host->SendEventToSink(&event);
    return;
  }
  int pressed = 0;
  if (button == 1) pressed = ui::EF_LEFT_MOUSE_BUTTON;
  if (button == 2) pressed = ui::EF_MIDDLE_MOUSE_BUTTON;
  if (button == 3) pressed = ui::EF_RIGHT_MOUSE_BUTTON;
  ui::EventType type;
  switch (kind) {
    case 0:
      type = pressed ? ui::EventType::kMouseDragged : ui::EventType::kMouseMoved;
      break;
    case 1:
      type = ui::EventType::kMousePressed;
      break;
    case 2:
      type = ui::EventType::kMouseReleased;
      break;
    case 3:
      type = ui::EventType::kMouseExited;
      break;
    default:
      return;
  }
  ui::MouseEvent event(type, point, point, now, flags | pressed, kind == 1 || kind == 2 ? pressed : 0);
  event.SetClickCount(std::clamp(clicks, 1, 3));
  host->SendEventToSink(&event);
}
#endif  // BUILDFLAG(IS_LINUX)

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

void SetPageFrame(oa_chrome_page_id page, int x, int y, int width, int height) {
  if (Page* found = Find(page)) {
    found->SetFrame(x, y, width, height);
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

void PageDevTools(oa_chrome_page_id page,
                  const char* method,
                  const char* params_json,
                  void (*done)(void* context, const char* result_json),
                  void* context) {
  Page* found = Find(page);
  SendDevToolsMethod(page, found ? found->contents() : nullptr, method, params_json, done, context);
}

void ClosePage(oa_chrome_page_id page) {
  ForgetDevToolsSession(page);
  auto it = Pages().find(page);
  if (it == Pages().end()) {
    return;
  }
  // Destroyed after the call that asked, never inside one of the page's own callbacks.
  ++g_pending_page_closes;
  std::unique_ptr<Page> closing = std::move(it->second);
  Pages().erase(it);
  CancelDisplayRequests(page);
  base::WeakPtr<Profile> profile;
  if (content::WebContents* contents = closing->contents()) {
    profile = Profile::FromBrowserContext(contents->GetBrowserContext())->GetWeakPtr();
  }
  Later(base::BindOnce(
      [](std::unique_ptr<Page> closing, oa_chrome_page_id page, base::WeakPtr<Profile> profile) {
        closing.reset();
        CloseStandaloneDialogs(page);
        Notify(g_events.page_closed, page);
        --g_pending_page_closes;
        ReportAllClosedIfQuitting();
        // An off-the-record profile whose last page went closes with its hidden window.
        Later(base::BindOnce(&ReleaseIdlePrivateHost, profile));
      },
      std::move(closing), page, profile));
}

void CloseAllPages(void (*done)()) {
  if (g_quitting) {
    return;
  }
  g_quitting = true;
#if BUILDFLAG(IS_LINUX)
  SetClipboardSink(nullptr);
#endif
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
