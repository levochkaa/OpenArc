// The extension calls the app makes through BrowserExtensionBridge.mm, as the CEF framework exports them
// (Chromium/chromium_src/cef/libcef/browser/chrome/extensions/chrome_extension_util.cc): the installed extensions,
// turning one on or off, its toolbar action and removing it. On the Chrome engine the app finds them in this
// framework (framework.exports). Chrome lists its own tabs to extensions, so the CEF bridge's tab calls do nothing.

#include <cstdlib>
#include <cstring>
#include <string>

#include "base/files/file_path.h"
#include "base/json/json_writer.h"
#include "base/values.h"
#include "chrome/browser/browser_process.h"
#include "chrome/browser/extensions/extension_action_runner.h"
#include "chrome/browser/profiles/profile.h"
#include "chrome/browser/profiles/profile_manager.h"
#include "components/sessions/content/session_tab_helper.h"
#include "content/public/browser/web_contents.h"
#include "extensions/browser/disable_reason.h"
#include "extensions/browser/extension_action.h"
#include "extensions/browser/extension_action_manager.h"
#include "extensions/browser/extension_registrar.h"
#include "extensions/browser/extension_registry.h"
#include "extensions/browser/uninstall_reason.h"
#include "extensions/common/extension.h"
#include "extensions/common/icons/extension_icon_set.h"
#include "extensions/common/manifest.h"
#include "extensions/common/manifest_handlers/icons_handler.h"
#include "openarc/chrome_page.h"
#include "openarc/extension_commands.h"
#include "url/gurl.h"

namespace {

char* CopyCString(const std::string& value) {
  char* result = static_cast<char*>(std::malloc(value.size() + 1));
  if (!result) {
    return nullptr;
  }
  std::memcpy(result, value.c_str(), value.size() + 1);
  return result;
}

Profile* ProfileForPath(const char* profile_path) {
  if (!profile_path || !g_browser_process || !g_browser_process->profile_manager()) {
    return nullptr;
  }
  ProfileManager* profiles = g_browser_process->profile_manager();
  const base::FilePath path = base::FilePath::FromUTF8Unsafe(profile_path);
  if (Profile* profile = profiles->GetProfileByPath(path)) {
    return profile;
  }
  return profiles->GetProfile(path);
}

bool IsUserVisibleExtension(const extensions::Extension* extension) {
  return extension && extension->manifest() && !extensions::Manifest::IsComponentLocation(extension->location()) &&
         !extension->was_installed_by_default() && !extension->was_installed_by_oem();
}

std::string SidePanelURLString(const extensions::Extension* extension) {
  const std::string* path = extension->manifest()->FindStringPath("side_panel.default_path");
  if (!path || path->empty()) {
    return std::string();
  }
  GURL url = extension->ResolveExtensionURL(*path);
  return url.is_valid() ? url.spec() : std::string();
}

std::string IconPath(const extensions::Extension* extension) {
  auto icon = extensions::IconsInfo::GetIconResource(extension, 32, ExtensionIconSet::Match::kBigger);
  if (icon.empty()) {
    icon = extensions::IconsInfo::GetIconResource(extension, 32, ExtensionIconSet::Match::kSmaller);
  }
  return icon.empty() ? std::string() : extension->path().Append(icon.relative_path()).AsUTF8Unsafe();
}

char* ActionResult(const std::string& kind, const GURL& url = GURL()) {
  base::DictValue payload;
  payload.Set("kind", kind);
  if (url.is_valid()) {
    payload.Set("urlString", url.spec());
  }
  std::string json;
  return base::JSONWriter::Write(payload, &json) ? CopyCString(json) : nullptr;
}

}  // namespace

extern "C" __attribute__((visibility("default"))) char* OpenArcCopyInstalledExtensionsJSON(const char* profile_path) {
  Profile* profile = ProfileForPath(profile_path);
  extensions::ExtensionRegistry* registry = profile ? extensions::ExtensionRegistry::Get(profile) : nullptr;
  if (!registry) {
    return nullptr;
  }
  base::ListValue payload;
  const auto installed = registry->GenerateInstalledExtensionsSet(extensions::ExtensionRegistry::ENABLED |
                                                                  extensions::ExtensionRegistry::DISABLED |
                                                                  extensions::ExtensionRegistry::TERMINATED);
  for (const auto& extension : installed) {
    if (!IsUserVisibleExtension(extension.get())) {
      continue;
    }
    base::DictValue item;
    item.Set("id", extension->id());
    item.Set("name", extension->name());
    item.Set("version", extension->version().GetString());
    item.Set("isEnabled", registry->enabled_extensions().Contains(extension->id()));
    if (std::string icon = IconPath(extension.get()); !icon.empty()) {
      item.Set("iconPath", icon);
    }
    if (std::string panel = SidePanelURLString(extension.get()); !panel.empty()) {
      item.Set("sidePanelURLString", panel);
    }
    item.Set("commands", openarc::ExtensionNamedCommands(extension.get()));
    payload.Append(std::move(item));
  }
  std::string json;
  return base::JSONWriter::Write(payload, &json) ? CopyCString(json) : nullptr;
}

extern "C" __attribute__((visibility("default"))) int OpenArcSetExtensionEnabled(const char* profile_path,
                                                                                const char* extension_id,
                                                                                int is_enabled) {
  if (!extension_id || !*extension_id) {
    return 0;
  }
  Profile* profile = ProfileForPath(profile_path);
  auto* registry = profile ? extensions::ExtensionRegistry::Get(profile) : nullptr;
  auto* registrar = profile ? extensions::ExtensionRegistrar::Get(profile) : nullptr;
  if (!registry || !registrar || !registrar->IsInitialized()) {
    return 0;
  }
  const std::string id(extension_id);
  const extensions::Extension* extension = registry->GetInstalledExtension(id);
  if (!IsUserVisibleExtension(extension)) {
    return 0;
  }
  if (registry->enabled_extensions().Contains(id) == static_cast<bool>(is_enabled)) {
    return 1;
  }
  if (is_enabled) {
    registrar->GrantPermissionsAndEnableExtension(*extension);
  } else {
    registrar->DisableExtension(id, {extensions::disable_reason::DISABLE_USER_ACTION});
  }
  return 1;
}

// Runs the extension's toolbar action on the page the user was last in: "popup" with the popup's address, which
// the app shows in its own popover, "sidePanel", or "handled" when the action ran by itself.
extern "C" __attribute__((visibility("default"))) char* OpenArcRunExtensionAction(const char* profile_path,
                                                                                 const char* extension_id) {
  if (!extension_id || !*extension_id) {
    return nullptr;
  }
  Profile* profile = ProfileForPath(profile_path);
  auto* registry = profile ? extensions::ExtensionRegistry::Get(profile) : nullptr;
  if (!registry) {
    return nullptr;
  }
  const std::string id(extension_id);
  const extensions::Extension* extension = registry->GetInstalledExtension(id);
  if (!IsUserVisibleExtension(extension) || !registry->enabled_extensions().Contains(id)) {
    return nullptr;
  }
  content::WebContents* contents = openarc::LastPageContents(profile);
  if (!contents) {
    return nullptr;
  }
  auto* actions = extensions::ExtensionActionManager::Get(profile);
  extensions::ExtensionAction* action = actions ? actions->GetExtensionAction(*extension) : nullptr;
  if (!action) {
    return ActionResult("handled");
  }
  const int tab_id = sessions::SessionTabHelper::IdForTab(contents).id();
  auto popup_url = [action, tab_id]() -> GURL {
    return action->GetIsVisible(tab_id) && action->HasPopup(tab_id) ? action->GetPopupUrl(tab_id) : GURL();
  };
  extensions::ExtensionActionRunner* runner = extensions::ExtensionActionRunner::GetForWebContents(contents);
  if (!runner) {
    GURL url = popup_url();
    return url.is_valid() ? ActionResult("popup", url) : nullptr;
  }
  switch (runner->RunAction(extension, /*grant_tab_permissions=*/true)) {
    case extensions::ExtensionAction::ShowAction::kShowPopup: {
      GURL url = popup_url();
      return url.is_valid() ? ActionResult("popup", url) : nullptr;
    }
    case extensions::ExtensionAction::ShowAction::kToggleSidePanel:
      return ActionResult("sidePanel");
    default:
      return ActionResult("handled");
  }
}

// Runs one of the extension's named commands on the page the user was last in, as its shortcut does: 1 when it ran.
extern "C" __attribute__((visibility("default"))) int OpenArcRunExtensionCommand(const char* profile_path,
                                                                                const char* extension_id,
                                                                                const char* command) {
  if (!extension_id || !*extension_id || !command || !*command) {
    return 0;
  }
  Profile* profile = ProfileForPath(profile_path);
  return profile && openarc::RunExtensionCommand(profile, openarc::LastPageContents(profile), extension_id, command)
             ? 1
             : 0;
}

extern "C" __attribute__((visibility("default"))) int OpenArcRemoveExtension(const char* profile_path,
                                                                            const char* extension_id) {
  if (!extension_id || !*extension_id) {
    return 0;
  }
  Profile* profile = ProfileForPath(profile_path);
  auto* registry = profile ? extensions::ExtensionRegistry::Get(profile) : nullptr;
  auto* registrar = profile ? extensions::ExtensionRegistrar::Get(profile) : nullptr;
  if (!registry || !registrar || !registrar->IsInitialized()) {
    return 0;
  }
  const std::string id(extension_id);
  if (!IsUserVisibleExtension(registry->GetInstalledExtension(id))) {
    return 0;
  }
  std::u16string error;
  return registrar->UninstallExtension(id, extensions::UNINSTALL_REASON_USER_INITIATED, &error) ? 1 : 0;
}

extern "C" __attribute__((visibility("default"))) void OpenArcFreeString(char* value) {
  std::free(value);
}
