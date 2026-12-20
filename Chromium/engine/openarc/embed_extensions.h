// The shell's extension calls on Windows and Linux (openarc_embed.h); embed_extensions.cc.
#ifndef OPENARC_EMBED_EXTENSIONS_H_
#define OPENARC_EMBED_EXTENSIONS_H_

namespace openarc::embed {

// The profile's extensions as JSON (id, name, version, isEnabled, iconPath, sidePanelURLString, commands); FreeString
// frees it.
char* InstalledExtensions(const char* profile_path);
// Runs an extension's toolbar action on the page in use: {"kind": "popup", "urlString": …}, "sidePanel" or "handled".
char* RunExtensionAction(const char* profile_path, const char* extension_id);
// Runs one of the extension's named commands on the page in use, as its shortcut does (page_context_command's
// extension_command).
bool RunExtensionCommand(const char* profile_path, const char* extension_id, const char* command);
bool SetExtensionEnabled(const char* profile_path, const char* extension_id, bool enabled);
bool RemoveExtension(const char* profile_path, const char* extension_id);
void FreeString(char* value);

}  // namespace openarc::embed

#endif  // OPENARC_EMBED_EXTENSIONS_H_
