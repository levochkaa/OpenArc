#ifndef OPENARC_BROWSER_GPUI_SHELL_MAIN_H_
#define OPENARC_BROWSER_GPUI_SHELL_MAIN_H_

#ifdef __cplusplus
extern "C" {
#endif

/// Loads the shell's library from the bundle's Frameworks folder and hands it the process. Returns the exit code:
/// 1, with the reason in the log, when the library is missing or does not load. Nothing else draws the windows.
int BrowserRunGPUIShell(int argc, char* argv[]);

#ifdef __cplusplus
}
#endif

#endif  // OPENARC_BROWSER_GPUI_SHELL_MAIN_H_
