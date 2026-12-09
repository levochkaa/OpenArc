#ifndef OPENARC_BROWSER_GPUI_SHELL_MAIN_H_
#define OPENARC_BROWSER_GPUI_SHELL_MAIN_H_

#ifdef __cplusplus
extern "C" {
#endif

/// BrowserRunGPUIShell's answer when the shell's library cannot load: main() goes on with AppKit.
#define BROWSER_GPUI_SHELL_NOT_LOADED (-1)

/// Whether this launch runs the GPUI shell (docs/gpui-shell.md) instead of the AppKit interface:
/// `--openarc-ui=gpui|appkit` on the command line, else `OPENARC_UI`, else Settings ▸ General ▸ Interface
/// (BrowserInterfaceChoice). Never when the bundle has no shell.
int BrowserShouldRunGPUIShell(void);

/// Loads the shell's library from the bundle's Frameworks folder and hands it the process. Returns
/// the exit code, or BROWSER_GPUI_SHELL_NOT_LOADED before anything started when the library does not load.
int BrowserRunGPUIShell(int argc, char* argv[]);

#ifdef __cplusplus
}
#endif

#endif  // OPENARC_BROWSER_GPUI_SHELL_MAIN_H_
