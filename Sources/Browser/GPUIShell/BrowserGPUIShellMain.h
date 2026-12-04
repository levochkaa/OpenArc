#ifndef OPENARC_BROWSER_GPUI_SHELL_MAIN_H_
#define OPENARC_BROWSER_GPUI_SHELL_MAIN_H_

#ifdef __cplusplus
extern "C" {
#endif

/// Whether this launch runs the GPUI shell (docs/gpui-shell.md) instead of the AppKit interface:
/// `--openarc-ui=gpui` on the command line, or `OPENARC_UI=gpui` in the environment.
int BrowserShouldRunGPUIShell(int argc, char* argv[]);

/// Loads the shell's library from the bundle's Frameworks folder and hands it the process. Returns
/// the exit code; 1 when the bundle has no shell.
int BrowserRunGPUIShell(int argc, char* argv[]);

#ifdef __cplusplus
}
#endif

#endif  // OPENARC_BROWSER_GPUI_SHELL_MAIN_H_
