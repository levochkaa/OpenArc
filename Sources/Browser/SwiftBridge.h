#ifndef OPENARC_BROWSER_SWIFT_BRIDGE_H_
#define OPENARC_BROWSER_SWIFT_BRIDGE_H_

#ifdef __cplusplus
extern "C" {
#endif

void BrowserStartLaunchWarmup(void);
void BrowserCreateApplication(void);
void BrowserContextInitialized(void);
int BrowserBeginTrace(void);
/// Writes the trace to `path`; `completion` runs on the main thread.
int BrowserEndTrace(const char* path, void (^completion)(void));
/// Puts the app's windows and pages away before the engine's run loop ends.
void BrowserPrepareApplicationForEngineShutdown(void);
/// 1 when Chromium runs in this process: the Chrome engine, OpenArc's only Chromium, loaded at launch. Fixed for the
/// process; only then may Chromium's functions run, whatever engine pages use now (BrowserActivePageEngine).
int BrowserUsesChromium(void);
// The Chrome engine's framework, which exports the extension calls; NULL when Chromium is not loaded.
void* BrowserChromeEngineHandle(void);
/// 1 while new pages open in WebKit alone: the active engine is WebKit. It changes with the engine setting.
int BrowserUsesWebKitEngine(void);
/// 1 while new pages open on Ladybird: the active engine is Ladybird. It changes with the engine setting.
int BrowserUsesLadybirdEngine(void);
/// The engine new pages open on, a BrowserEngine raw value: the launch engine at first, then the one the engine
/// setting switched to while the app runs (BrowserActivatePageEngine).
int BrowserActivePageEngine(void);
/// Moves the app's pages to `engine` (a BrowserEngine raw value) without a relaunch, loading Ladybird first when it
/// is not loaded yet. Returns 0 when this process cannot run that engine: the Chrome engine loads only at launch.
/// Posts BrowserEngineChoice.activeEngineDidChangeNotification on a change.
int BrowserActivatePageEngine(int engine);
/// 1 when this process can switch its pages to `engine` (a BrowserEngine raw value) without a relaunch.
int BrowserCanActivatePageEngine(int engine);
/// Ends the app's run loop: WebKit's, Chrome's orderly quit on the Chrome engine, or Ladybird's.
void BrowserStopApplicationLoop(void);

#ifdef __OBJC__

#import <AppKit/AppKit.h>
#import <Foundation/Foundation.h>

typedef void (^BrowserPermissionCompletion)(BOOL granted);

BOOL BrowserLoadRuntimeConfiguration(NSString** main_bundle_path,
                                     NSString** root_cache_path,
                                     NSString** cache_path);
/// The default profile's session folder, which holds OpenArc.sqlite.
NSString* BrowserSessionStoragePath(void);
/// The Chrome engine's Chromium version, from its framework in the bundle; nil when the bundle carries none.
NSString* BrowserChromiumVersionString(void);
/// The Ladybird engine's version, nil unless this process runs on Ladybird.
NSString* BrowserLadybirdVersionString(void);
/// Stores cookies (BrowserTabControllerDriver.importCookies's dictionaries) in Ladybird's cookie jar; 0 off Ladybird.
NSInteger BrowserLadybirdImportCookies(NSArray<NSDictionary<NSString*, id>*>* cookies);
void BrowserSetBatterySaverModeEnabled(BOOL enabled);

void BrowserRequestNotificationPermission(NSString* origin,
                                          BrowserPermissionCompletion completion);
NSString* BrowserCopyInstalledExtensionsJSON(NSString* profile_path);
BOOL BrowserSetExtensionEnabled(NSString* profile_path, NSString* extension_id,
                                BOOL is_enabled);
NSString* BrowserRunExtensionAction(NSString* profile_path,
                                    NSString* extension_id);
BOOL BrowserRemoveExtension(NSString* profile_path, NSString* extension_id);
BOOL BrowserRunExtensionCommand(NSString* profile_path,
                                NSString* extension_id,
                                NSString* command);

#endif

#ifdef __cplusplus
}
#endif

#endif  // OPENARC_BROWSER_SWIFT_BRIDGE_H_
