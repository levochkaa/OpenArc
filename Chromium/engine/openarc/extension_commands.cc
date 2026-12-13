// See extension_commands.h. The event as Chrome's ExtensionKeybindingRegistry::CommandExecuted sends it.
#include "openarc/extension_commands.h"

#include <memory>
#include <utility>

#include "base/functional/bind.h"
#include "base/memory/ref_counted.h"
#include "base/strings/utf_string_conversions.h"
#include "chrome/browser/extensions/extension_tab_util.h"
#include "chrome/browser/profiles/profile.h"
#include "content/public/browser/web_contents.h"
#include "extensions/browser/event_router.h"
#include "extensions/browser/extension_event_histogram_value.h"
#include "extensions/browser/extension_registry.h"
#include "extensions/browser/permissions/active_tab_permission_granter.h"
#include "extensions/common/api/commands/commands_handler.h"
#include "extensions/common/extension.h"
#include "extensions/common/mojom/context_type.mojom.h"

namespace openarc {

namespace {

void DispatchCommand(Profile* profile,
                     const std::string& extension_id,
                     const std::string& command,
                     content::WebContents* contents) {
  auto* registry = extensions::ExtensionRegistry::Get(profile);
  const extensions::Extension* extension =
      registry ? registry->enabled_extensions().GetByID(extension_id) : nullptr;
  if (!extension) {
    return;
  }
  auto args = base::MakeRefCounted<extensions::EventArgs>();
  args->data.Append(command);
  base::Value tab;
  if (contents) {
    auto scrub = extensions::ExtensionTabUtil::GetScrubTabBehavior(
        extension, extensions::mojom::ContextType::kPrivilegedExtension, contents);
    tab = base::Value(extensions::ExtensionTabUtil::CreateTabObject(contents, scrub, extension).ToValue());
  }
  args->data.Append(std::move(tab));
  auto event = std::make_unique<extensions::Event>(extensions::events::COMMANDS_ON_COMMAND, "commands.onCommand",
                                                   std::move(args), profile);
  event->user_gesture = extensions::EventRouter::UserGestureState::kEnabled;
  extensions::EventRouter::Get(profile)->DispatchEventToExtension(extension_id, std::move(event));
}

}  // namespace

base::ListValue ExtensionNamedCommands(const extensions::Extension* extension) {
  base::ListValue commands;
  const auto* named = extension ? extensions::CommandsInfo::GetNamedCommands(extension) : nullptr;
  if (!named) {
    return commands;
  }
  for (const auto& [name, command] : *named) {
    if (command.description().empty()) {
      continue;
    }
    base::DictValue item;
    item.Set("name", name);
    item.Set("description", base::UTF16ToUTF8(command.description()));
    commands.Append(std::move(item));
  }
  return commands;
}

bool RunExtensionCommand(Profile* profile,
                         content::WebContents* contents,
                         const std::string& extension_id,
                         const std::string& command) {
  if (contents && contents->GetBrowserContext() != profile) {
    return false;
  }
  auto* registry = profile ? extensions::ExtensionRegistry::Get(profile) : nullptr;
  const extensions::Extension* extension =
      registry ? registry->enabled_extensions().GetByID(extension_id) : nullptr;
  const auto* named = extension ? extensions::CommandsInfo::GetNamedCommands(extension) : nullptr;
  if (!named || !named->contains(command)) {
    return false;
  }
  auto* granter = contents ? extensions::ActiveTabPermissionGranter::FromWebContents(contents) : nullptr;
  if (!granter) {
    DispatchCommand(profile, extension_id, command, contents);
    return true;
  }
  granter->GrantIfRequested(
      extension, base::BindOnce(
                     [](base::WeakPtr<content::WebContents> contents, std::string extension_id, std::string command) {
                       if (contents) {
                         DispatchCommand(Profile::FromBrowserContext(contents->GetBrowserContext()), extension_id,
                                         command, contents.get());
                       }
                     },
                     contents->GetWeakPtr(), extension_id, command));
  return true;
}

}  // namespace openarc
