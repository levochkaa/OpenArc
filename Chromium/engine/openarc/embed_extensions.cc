// The shell's extension calls on Windows and Linux (openarc_embed.h), as extension_bridge.mm answers them on macOS:
// the installed extensions, an extension's toolbar action and removing one. The action runs on the page in use, the
// hidden browser's active tab; a popup's address goes back to the shell, which shows it in a window of its own.

#include "openarc/embed_extensions.h"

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
#include "openarc/embed_page.h"
#include "openarc/extension_commands.h"
#include "url/gurl.h"

namespace openarc::embed {

namespace {

char* CopyCString(const std::string& value) {
  char* result = static_cast<char*>(std::malloc(value.size() + 1));
  if (!result) {
    return nullptr;
  }
  std::memcpy(result, value.c_str(), value.size() + 1);
  return result;
}

// The profile at the shell's path when one is loaded there, else the one pages open in.
Profile* ProfileForPath(const char* profile_path) {
  if (profile_path && *profile_path && g_browser_process && g_browser_process->profile_manager()) {
    if (Profile* profile =
            g_browser_process->profile_manager()->GetProfileByPath(base::FilePath::FromUTF8Unsafe(profile_path))) {
      return profile;
    }
  }
  return PagesProfile();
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

char* InstalledExtensions(const char* profile_path) {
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

// "popup" with the popup's address, "sidePanel", or "handled" when the action ran by itself.
char* RunExtensionAction(const char* profile_path, const char* extension_id) {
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
  content::WebContents* contents = PageInUse(profile);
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

bool RunExtensionCommand(const char* profile_path, const char* extension_id, const char* command) {
  if (!extension_id || !*extension_id || !command || !*command) {
    return false;
  }
  Profile* profile = ProfileForPath(profile_path);
  return profile && openarc::RunExtensionCommand(profile, PageInUse(profile), extension_id, command);
}

bool SetExtensionEnabled(const char* profile_path, const char* extension_id, bool enabled) {
  if (!extension_id || !*extension_id) {
    return false;
  }
  Profile* profile = ProfileForPath(profile_path);
  if (!profile || (profile_path && *profile_path &&
                   profile->GetPath() != base::FilePath::FromUTF8Unsafe(profile_path))) {
    return false;
  }
  auto* registry = extensions::ExtensionRegistry::Get(profile);
  auto* registrar = extensions::ExtensionRegistrar::Get(profile);
  const std::string id(extension_id);
  if (!registry || !registrar || !registrar->IsInitialized() ||
      !IsUserVisibleExtension(registry->GetInstalledExtension(id))) {
    return false;
  }
  if (registry->enabled_extensions().Contains(id) != enabled) {
    if (enabled) {
      registrar->EnableExtension(id);
    } else {
      registrar->DisableExtension(id, {extensions::disable_reason::DISABLE_USER_ACTION});
    }
  }
  return registry->enabled_extensions().Contains(id) == enabled;
}

bool RemoveExtension(const char* profile_path, const char* extension_id) {
  if (!extension_id || !*extension_id) {
    return false;
  }
  Profile* profile = ProfileForPath(profile_path);
  auto* registry = profile ? extensions::ExtensionRegistry::Get(profile) : nullptr;
  auto* registrar = profile ? extensions::ExtensionRegistrar::Get(profile) : nullptr;
  if (!registry || !registrar || !registrar->IsInitialized()) {
    return false;
  }
  const std::string id(extension_id);
  if (!IsUserVisibleExtension(registry->GetInstalledExtension(id))) {
    return false;
  }
  std::u16string error;
  return registrar->UninstallExtension(id, extensions::UNINSTALL_REASON_USER_INITIATED, &error);
}

void FreeString(char* value) {
  std::free(value);
}

}  // namespace openarc::embed
