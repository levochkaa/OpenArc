#ifndef OPENARC_BROWSER_SWIFT_BRIDGE_H_
#define OPENARC_BROWSER_SWIFT_BRIDGE_H_

#ifdef __OBJC__

#import <AppKit/AppKit.h>
#import <Foundation/Foundation.h>

#ifdef __cplusplus
extern "C" {
#endif

/// The app's paths for this launch (BrowserRuntimeConfiguration); NO when they cannot be made.
BOOL BrowserLoadRuntimeConfiguration(NSString** main_bundle_path,
                                     NSString** root_cache_path,
                                     NSString** cache_path);
/// The default profile's session folder, which holds OpenArc.sqlite.
NSString* BrowserSessionStoragePath(void);
/// Limits the Chrome engine's pages to 30 frames a second; nothing where Chromium is not loaded.
void BrowserSetBatterySaverModeEnabled(BOOL enabled);

#ifdef __cplusplus
}
#endif

#endif

#endif  // OPENARC_BROWSER_SWIFT_BRIDGE_H_
