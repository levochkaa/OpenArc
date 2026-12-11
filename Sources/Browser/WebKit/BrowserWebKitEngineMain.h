#ifndef OPENARC_BROWSER_WEBKIT_ENGINE_MAIN_H_
#define OPENARC_BROWSER_WEBKIT_ENGINE_MAIN_H_

#ifdef __cplusplus
extern "C" {
#endif

/// 1 when this launch should run on WebKit: chosen, or the bundle carries neither the Chrome engine nor Ladybird.
int BrowserShouldRunWebKitEngine(void);
/// Records the engine this launch runs on (a BrowserEngine raw value), the active page engine at first. main() calls
/// it before the engine starts.
void BrowserMarkLaunchEngine(int engine);
/// Runs the process on WebKit alone, start to quit. No Chromium loads.
int BrowserRunWebKitEngine(int argc, char* _Nonnull argv[_Nonnull]);

#ifdef __cplusplus
}
#endif

#endif  // OPENARC_BROWSER_WEBKIT_ENGINE_MAIN_H_
