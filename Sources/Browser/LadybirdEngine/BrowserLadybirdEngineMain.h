#ifndef OPENARC_BROWSER_LADYBIRD_ENGINE_MAIN_H_
#define OPENARC_BROWSER_LADYBIRD_ENGINE_MAIN_H_

#import <Foundation/Foundation.h>

#import "Browser/SwiftBridge.h"

#ifdef __cplusplus
extern "C" {
#endif

@protocol BrowserLadybirdEngine;

/// The engine's class methods; nil until Ladybird is loaded, at launch or by a switch to it.
Class<BrowserLadybirdEngine> _Nullable BrowserLadybirdEngineClass(void);
/// 1 when this launch should run on Ladybird: chosen, and the bundle carries its framework.
int BrowserShouldRunLadybirdEngine(void);
/// 1 once Ladybird's framework is loaded and its application runs, at launch or inside another engine's process.
int BrowserLadybirdEngineLoaded(void);
/// Starts Ladybird inside the running process, beside the launch engine (CEF, Chrome or WebKit), whose run loop it
/// shares. Returns 1 when Ladybird runs, already or now.
int BrowserLoadLadybirdEngine(void);
/// Runs the process on Ladybird, start to quit, with its profile beside Chromium's data in `cache_root`'s parent.
int BrowserRunLadybirdEngine(int argc, char* _Nonnull argv[_Nonnull], NSString* _Nonnull cache_root);

#ifdef __cplusplus
}
#endif

#endif  // OPENARC_BROWSER_LADYBIRD_ENGINE_MAIN_H_
