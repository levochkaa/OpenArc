// An extension's named commands (`commands` in its manifest), which OpenArc's command bar lists by their description
// and runs as their keyboard shortcuts do: the same on macOS (extension_bridge.mm) and on Windows and Linux
// (embed_extensions.cc).
#ifndef OPENARC_EXTENSION_COMMANDS_H_
#define OPENARC_EXTENSION_COMMANDS_H_

#include <string>

#include "base/values.h"

class Profile;

namespace content {
class WebContents;
}  // namespace content

namespace extensions {
class Extension;
}  // namespace extensions

namespace openarc {

// The extension's named commands, each {"name", "description"}; the toolbar action's own command is not among them.
base::ListValue ExtensionNamedCommands(const extensions::Extension* extension);

// Runs the named command of the enabled extension `extension_id` on `contents` (the page in use, or none), as its
// shortcut does: the page's activeTab permission first when asked for, then `commands.onCommand`. False when the
// extension is not enabled or has no such command.
bool RunExtensionCommand(Profile* profile,
                         content::WebContents* contents,
                         const std::string& extension_id,
                         const std::string& command);

}  // namespace openarc

#endif  // OPENARC_EXTENSION_COMMANDS_H_
