// The Mac context menu of OpenArc's pages (patches/mac-context-menu.patch): OpenArc's app lays it out from what is
// under the pointer and from Chrome's own menu, as its own items and Chrome's, and Chrome's menu controller shows it
// with Chrome's icons, its Services and its live updates (spelling). Chrome's items still run in Chrome's menu.

#import "openarc/chrome_page.h"

#include <map>
#include <memory>
#include <string>
#include <string_view>
#include <vector>

#include "base/memory/raw_ref.h"
#include "base/strings/string_number_conversions.h"
#include "base/strings/string_util.h"
#include "base/strings/sys_string_conversions.h"
#include "chrome/app/chrome_command_ids.h"
#include "chrome/browser/extensions/context_menu_matcher.h"
#include "components/renderer_context_menu/render_view_context_menu_base.h"
#include "chrome/browser/openarc_engine_hooks.h"
#include "content/public/browser/context_menu_params.h"
#include "content/public/browser/navigation_controller.h"
#include "content/public/browser/web_contents.h"
#include "third_party/blink/public/common/context_menu_data/context_menu_data.h"
#include "third_party/blink/public/common/context_menu_data/edit_flags.h"
#include "third_party/blink/public/mojom/context_menu/context_menu.mojom.h"
#include "ui/base/models/image_model.h"
#include "ui/menus/cocoa/text_services_context_menu.h"
#include "ui/menus/simple_menu_model.h"

namespace openarc {
namespace {

// The app's own items take ids Chrome's commands never use.
constexpr int kFirstAppCommand = 61000;
constexpr int kLastAppCommand = 61999;

struct NamedCommand {
  const char* name;
  int id;
};

// Chrome's commands the app may place by name.
constexpr NamedCommand kNamedCommands[] = {
    {"back", IDC_BACK},
    {"forward", IDC_FORWARD},
    {"reload", IDC_RELOAD},
    {"savePage", IDC_SAVE_PAGE},
    {"print", IDC_PRINT},
    {"viewSource", IDC_VIEW_SOURCE},
    {"inspect", IDC_CONTENT_CONTEXT_INSPECTELEMENT},
    {"openLinkNewTab", IDC_CONTENT_CONTEXT_OPENLINKNEWTAB},
    {"openLinkNewWindow", IDC_CONTENT_CONTEXT_OPENLINKNEWWINDOW},
    {"saveLinkAs", IDC_CONTENT_CONTEXT_SAVELINKAS},
    {"copyLinkLocation", IDC_CONTENT_CONTEXT_COPYLINKLOCATION},
    {"openImageNewTab", IDC_CONTENT_CONTEXT_OPENIMAGENEWTAB},
    {"openMediaNewTab", IDC_CONTENT_CONTEXT_OPENAVNEWTAB},
    {"saveImageAs", IDC_CONTENT_CONTEXT_SAVEIMAGEAS},
    {"saveMediaAs", IDC_CONTENT_CONTEXT_SAVEAVAS},
    {"copyImage", IDC_CONTENT_CONTEXT_COPYIMAGE},
    {"copyImageLocation", IDC_CONTENT_CONTEXT_COPYIMAGELOCATION},
    {"copyMediaLocation", IDC_CONTENT_CONTEXT_COPYAVLOCATION},
    {"saveVideoFrameAs", IDC_CONTENT_CONTEXT_SAVEVIDEOFRAMEAS},
    {"copyVideoFrame", IDC_CONTENT_CONTEXT_COPYVIDEOFRAME},
    {"pictureInPicture", IDC_CONTENT_CONTEXT_PICTUREINPICTURE},
    {"cast", IDC_ROUTE_MEDIA},
    {"loop", IDC_CONTENT_CONTEXT_LOOP},
    {"controls", IDC_CONTENT_CONTEXT_CONTROLS},
    {"undo", IDC_CONTENT_CONTEXT_UNDO},
    {"redo", IDC_CONTENT_CONTEXT_REDO},
    {"cut", IDC_CONTENT_CONTEXT_CUT},
    {"copy", IDC_CONTENT_CONTEXT_COPY},
    {"paste", IDC_CONTENT_CONTEXT_PASTE},
    {"pasteAndMatchStyle", IDC_CONTENT_CONTEXT_PASTE_AND_MATCH_STYLE},
    {"delete", IDC_CONTENT_CONTEXT_DELETE},
    {"selectAll", IDC_CONTENT_CONTEXT_SELECTALL},
    {"languageSettings", IDC_CONTENT_CONTEXT_LANGUAGE_SETTINGS},
    {"lookUp", IDC_CONTENT_CONTEXT_LOOK_UP},
    {"emoji", IDC_CONTENT_CONTEXT_EMOJI},
    {"exitFullscreen", IDC_CONTENT_CONTEXT_EXIT_FULLSCREEN},
    {"speech", ui::TextServicesContextMenu::kSpeechMenu},
    {"writingDirection", ui::TextServicesContextMenu::kWritingDirectionMenu},
};

int CommandForName(const std::string& name) {
  for (const NamedCommand& command : kNamedCommands) {
    if (name == command.name) {
      return command.id;
    }
  }
  return -1;
}

std::string KeyForCommand(int command) {
  for (const NamedCommand& named : kNamedCommands) {
    if (named.id == command) {
      return std::string("chrome:") + named.name;
    }
  }
  return "chrome:" + std::to_string(command);
}

const char* GroupForCommand(int command) {
  if ((command >= IDC_SPELLCHECK_SUGGESTION_0 && command <= IDC_SPELLCHECK_SUGGESTION_0 + 4) ||
      command == IDC_SPELLCHECK_ADD_TO_DICTIONARY || command == IDC_SPELLCHECK_REMOVE_FROM_DICTIONARY ||
      command == IDC_CONTENT_CONTEXT_SPELLING_SUGGESTION || command == IDC_CONTENT_CONTEXT_SPELLING_TOGGLE ||
      command == IDC_SPELLCHECK_MENU || command == IDC_CHECK_SPELLING_WHILE_TYPING) {
    return "spelling";
  }
  if (extensions::ContextMenuMatcher::IsExtensionsCustomCommandId(command)) {
    return "extension";
  }
  if ((command >= IDC_CONTENT_CONTEXT_AUTOFILL_FEEDBACK &&
       command <= IDC_CONTENT_CONTEXT_AUTOFILL_FALLBACK_PASSWORDS_USE_PASSKEY_FROM_ANOTHER_DEVICE) ||
      command == IDC_CONTENT_CONTEXT_GENERATEPASSWORD || command == IDC_CONTENT_CONTEXT_SHOWALLSAVEDPASSWORDS ||
      command == IDC_CONTENT_CONTEXT_USE_PASSKEY_FROM_ANOTHER_DEVICE) {
    return "autofill";
  }
  if (command >= ui::TextServicesContextMenu::kSpeechMenu &&
      command <= ui::TextServicesContextMenu::kWritingDirectionRtl) {
    return "services";
  }
  if (RenderViewContextMenuBase::IsContentCustomCommandId(command)) {
    return "custom";
  }
  return "";
}

NSString* TypeName(ui::MenuModel::ItemType type) {
  switch (type) {
    case ui::MenuModel::TYPE_SEPARATOR:
      return @"separator";
    case ui::MenuModel::TYPE_CHECK:
      return @"check";
    case ui::MenuModel::TYPE_RADIO:
      return @"radio";
    case ui::MenuModel::TYPE_SUBMENU:
    case ui::MenuModel::TYPE_ACTIONABLE_SUBMENU:
      return @"submenu";
    case ui::MenuModel::TYPE_TITLE:
      return @"title";
    default:
      return @"command";
  }
}

// Menus read "&" as the mark of a mnemonic; "&&" shows one.
std::u16string MenuLabel(NSString* title) {
  std::u16string label = base::SysNSStringToUTF16(title ?: @"");
  base::ReplaceSubstringsAfterOffset(&label, 0, u"&", u"&&");
  return label;
}

NSString* String(const std::u16string& text) {
  return base::SysUTF16ToNSString(text);
}

NSString* URLString(const GURL& url) {
  return url.is_valid() ? base::SysUTF8ToNSString(url.spec()) : @"";
}

NSDictionary<NSString*, id>* ContextFor(content::WebContents* contents, const content::ContextMenuParams& params) {
  NSString* mediaType = @"";
  switch (params.media_type) {
    case blink::mojom::ContextMenuDataMediaType::kImage:
      mediaType = @"image";
      break;
    case blink::mojom::ContextMenuDataMediaType::kVideo:
      mediaType = @"video";
      break;
    case blink::mojom::ContextMenuDataMediaType::kAudio:
      mediaType = @"audio";
      break;
    default:
      break;
  }
  const int edit = params.edit_flags;
  const int media = params.media_flags;
  content::NavigationController& controller = contents->GetController();
  return @{
    @"link" : URLString(params.link_url),
    @"linkText" : String(params.link_text),
    @"source" : URLString(params.src_url),
    @"mediaType" : mediaType,
    @"selection" : String(params.selection_text),
    @"frameURL" : URLString(params.frame_url),
    @"pageURL" : URLString(params.page_url),
    @"x" : @(params.x),
    @"y" : @(params.y),
    @"editable" : @(params.is_editable),
    @"misspelled" : @(!params.misspelled_word.empty()),
    @"canUndo" : @((edit & blink::kCanUndo) != 0),
    @"canRedo" : @((edit & blink::kCanRedo) != 0),
    @"canCut" : @((edit & blink::kCanCut) != 0),
    @"canCopy" : @((edit & blink::kCanCopy) != 0),
    @"canPaste" : @((edit & blink::kCanPaste) != 0),
    @"canDelete" : @((edit & blink::kCanDelete) != 0),
    @"canSelectAll" : @((edit & blink::kCanSelectAll) != 0),
    @"canLoop" : @((media & blink::ContextMenuData::kMediaCanLoop) != 0),
    @"loop" : @((media & blink::ContextMenuData::kMediaLoop) != 0),
    @"canToggleControls" : @((media & blink::ContextMenuData::kMediaCanToggleControls) != 0),
    @"controls" : @((media & blink::ContextMenuData::kMediaControls) != 0),
    @"canGoBack" : @(controller.CanGoBack()),
    @"canGoForward" : @(controller.CanGoForward()),
  };
}

// The menu the app laid out. Chrome's items keep their command ids, so Chrome runs them and updates them while the
// menu shows; the app's items take ids of their own and go back to the page's delegate.
class PageMenu : public ui::SimpleMenuModel, public ui::SimpleMenuModel::Delegate {
 public:
  PageMenu(ui::SimpleMenuModel& chrome_menu, ui::SimpleMenuModel::Delegate& chrome_delegate, OpenArcChromePage* page)
      : ui::SimpleMenuModel(this), chrome_menu_(chrome_menu), chrome_(chrome_delegate), page_(page) {}

  // Fills `menu` (this one or a submenu) from the app's items.
  void Fill(ui::SimpleMenuModel& menu, NSArray<NSDictionary<NSString*, id>*>* items) {
    for (NSDictionary<NSString*, id>* item in items) {
      if (![item isKindOfClass:NSDictionary.class]) {
        continue;
      }
      if ([item[@"separator"] boolValue]) {
        if (menu.GetItemCount() > 0 && menu.GetTypeAt(menu.GetItemCount() - 1) != TYPE_SEPARATOR) {
          menu.AddSeparator(ui::NORMAL_SEPARATOR);
        }
        continue;
      }
      NSString* title = [item[@"title"] isKindOfClass:NSString.class] ? item[@"title"] : nil;
      if ([item[@"items"] isKindOfClass:NSArray.class]) {
        auto submenu = std::make_unique<ui::SimpleMenuModel>(this);
        Fill(*submenu, item[@"items"]);
        if (submenu->GetItemCount() > 0) {
          menu.AddSubMenu(NextAppCommand(@""), MenuLabel(title), submenu.get());
          submenus_.push_back(std::move(submenu));
        }
        continue;
      }
      if ([item[@"command"] isKindOfClass:NSString.class]) {
        const int command = NextAppCommand(item[@"command"]);
        app_enabled_[command] = item[@"enabled"] == nil || [item[@"enabled"] boolValue];
        if (item[@"checked"] != nil) {
          app_checked_[command] = [item[@"checked"] boolValue];
          menu.AddCheckItem(command, MenuLabel(title));
        } else {
          menu.AddItem(command, MenuLabel(title));
        }
        continue;
      }
      if ([item[@"key"] isKindOfClass:NSString.class]) {
        AddChromeItem(menu, base::SysNSStringToUTF8(item[@"key"]), title);
      }
    }
    // No separator at the end.
    if (menu.GetItemCount() > 0 && menu.GetTypeAt(menu.GetItemCount() - 1) == TYPE_SEPARATOR) {
      menu.RemoveItemAt(menu.GetItemCount() - 1);
    }
  }

  // ui::SimpleMenuModel::Delegate:
  bool IsCommandIdChecked(int command) const override {
    if (IsAppCommand(command)) {
      auto it = app_checked_.find(command);
      return it != app_checked_.end() && it->second;
    }
    return chrome_->IsCommandIdChecked(command);
  }
  bool IsCommandIdEnabled(int command) const override {
    if (IsAppCommand(command)) {
      auto it = app_enabled_.find(command);
      return it == app_enabled_.end() || it->second;
    }
    return chrome_->IsCommandIdEnabled(command);
  }
  bool IsCommandIdVisible(int command) const override {
    return IsAppCommand(command) || chrome_->IsCommandIdVisible(command);
  }
  bool IsItemForCommandIdDynamic(int command) const override {
    return !IsAppCommand(command) && chrome_->IsItemForCommandIdDynamic(command);
  }
  std::u16string GetLabelForCommandId(int command) const override {
    return chrome_->GetLabelForCommandId(command);
  }
  void ExecuteCommand(int command, int event_flags) override {
    if (!IsAppCommand(command)) {
      chrome_->ExecuteCommand(command, event_flags);
      return;
    }
    auto it = app_commands_.find(command);
    OpenArcChromePage* page = page_;
    id<BrowserChromePageDelegate> delegate = page.delegate;
    if (it == app_commands_.end() || it->second.length == 0 ||
        ![delegate respondsToSelector:@selector(chromePage:performContextMenuCommand:)]) {
      return;
    }
    NSString* app_command = it->second;
    // After the menu has closed, as Chrome runs its own items.
    dispatch_async(dispatch_get_main_queue(), ^{
      [delegate chromePage:page performContextMenuCommand:app_command];
    });
  }
  void OnMenuWillShow(ui::SimpleMenuModel* source) override {
    // Chrome counts the menu as showing (and the page as having it) by its own model.
    if (source == this) {
      chrome_->OnMenuWillShow(&chrome_menu_.get());
    }
  }
  void MenuClosed(ui::SimpleMenuModel* source) override {
    if (source == this) {
      chrome_->MenuClosed(&chrome_menu_.get());
    }
  }

 private:
  static bool IsAppCommand(int command) { return command >= kFirstAppCommand && command <= kLastAppCommand; }

  int NextAppCommand(NSString* app_command) {
    const int command = next_app_command_++;
    app_commands_[command] = [app_command copy];
    return command;
  }

  // One of Chrome's items, as in Chrome's menu, or one of Chrome's named commands its menu left out (only with a
  // title of the app's).
  void AddChromeItem(ui::SimpleMenuModel& menu, const std::string& key, NSString* title) {
    if (!base::StartsWith(key, "chrome:")) {
      return;
    }
    const std::string name = key.substr(7);
    int command = CommandForName(name);
    if (command < 0 && !base::StringToInt(name, &command)) {
      return;
    }
    const std::optional<size_t> index = chrome_menu_->GetIndexOfCommandId(command);
    if (!index) {
      // Chrome's submenus (Speech, Writing Direction) come only from its menu.
      if (title.length > 0 && CommandForName(name) >= 0 && std::string_view(GroupForCommand(command)) != "services") {
        menu.AddItem(command, MenuLabel(title));
      }
      return;
    }
    const std::u16string label = title.length > 0 ? MenuLabel(title) : chrome_menu_->GetLabelAt(*index);
    switch (chrome_menu_->GetTypeAt(*index)) {
      case TYPE_SEPARATOR:
        return;
      case TYPE_CHECK:
        menu.AddCheckItem(command, label);
        break;
      case TYPE_RADIO:
        menu.AddRadioItem(command, label, chrome_menu_->GetGroupIdAt(*index));
        break;
      case TYPE_SUBMENU:
      case TYPE_ACTIONABLE_SUBMENU:
        if (ui::MenuModel* submenu = chrome_menu_->GetSubmenuModelAt(*index)) {
          menu.AddSubMenu(command, label, submenu);
        }
        break;
      case TYPE_TITLE:
        menu.AddTitle(label);
        return;
      default:
        menu.AddItem(command, label);
        break;
    }
    const ui::ImageModel icon = chrome_menu_->GetIconAt(*index);
    if (!icon.IsEmpty()) {
      menu.SetIcon(menu.GetItemCount() - 1, icon);
    }
  }

  const raw_ref<ui::SimpleMenuModel> chrome_menu_;
  const raw_ref<ui::SimpleMenuModel::Delegate> chrome_;
  OpenArcChromePage* __weak page_;
  std::vector<std::unique_ptr<ui::SimpleMenuModel>> submenus_;
  std::map<int, NSString*> app_commands_;
  std::map<int, bool> app_enabled_;
  std::map<int, bool> app_checked_;
  int next_app_command_ = kFirstAppCommand;
};

std::unique_ptr<ui::MenuModel> PageContextMenuModel(content::WebContents* contents,
                                                    const content::ContextMenuParams& params,
                                                    ui::SimpleMenuModel& chrome_menu,
                                                    RenderViewContextMenuBase& chrome_delegate) {
  OpenArcChromePage* page = PageForContents(contents);
  id<BrowserChromePageDelegate> delegate = page.delegate;
  if (!page ||
      ![delegate respondsToSelector:@selector(chromePage:contextMenuItemsForContext:chromeItems:)]) {
    return nullptr;
  }
  NSMutableArray<NSDictionary<NSString*, id>*>* chromeItems = [NSMutableArray array];
  for (size_t index = 0; index < chrome_menu.GetItemCount(); ++index) {
    const int command = chrome_menu.GetCommandIdAt(index);
    const ui::MenuModel::ItemType type = chrome_menu.GetTypeAt(index);
    [chromeItems addObject:@{
      @"key" : base::SysUTF8ToNSString(KeyForCommand(command)),
      @"group" : @(GroupForCommand(command)),
      @"title" : String(chrome_menu.GetLabelAt(index)),
      @"type" : TypeName(type),
      @"enabled" : @(chrome_menu.IsEnabledAt(index)),
      @"checked" : @(chrome_menu.IsItemCheckedAt(index)),
    }];
  }
  NSArray<NSDictionary<NSString*, id>*>* items = [delegate chromePage:page
                                           contextMenuItemsForContext:ContextFor(contents, params)
                                                          chromeItems:chromeItems];
  if (![items isKindOfClass:NSArray.class]) {
    return nullptr;
  }
  auto menu = std::make_unique<PageMenu>(chrome_menu, chrome_delegate, page);
  menu->Fill(*menu, items);
  if (menu->GetItemCount() == 0) {
    return nullptr;
  }
  return menu;
}

}  // namespace

void StartContextMenus() {
  g_page_context_menu_model = &PageContextMenuModel;
}

}  // namespace openarc
