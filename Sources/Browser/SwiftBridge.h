#ifndef OPENARC_BROWSER_SWIFT_BRIDGE_H_
#define OPENARC_BROWSER_SWIFT_BRIDGE_H_

#ifdef __cplusplus
extern "C" {
#endif

void BrowserStartLaunchWarmup(void);
void BrowserCreateApplication(void);
void BrowserContextInitialized(void);
int BrowserHasOpenBrowsers(void);
void BrowserCloseAllBrowsers(void);
int BrowserBeginTrace(void);
/// Writes the trace to `path`; `completion` runs on the main thread.
int BrowserEndTrace(const char* path, void (^completion)(void));
void BrowserPrepareApplicationForCefShutdown(void);
/// 1 when this process runs on the Chrome engine (Chrome's own framework). Fixed at launch: CEF is never loaded
/// then. Whether pages open there is BrowserActivePageEngine's.
int BrowserUsesChromeEngine(void);
// The Chrome engine's framework, which exports the extension calls CEF's framework does; NULL on other engines.
void* BrowserChromeEngineHandle(void);
/// 1 while new pages open in WebKit alone: the active engine is WebKit. It changes with the engine setting.
int BrowserUsesWebKitEngine(void);
/// 1 while new pages open on Ladybird: the active engine is Ladybird. It changes with the engine setting.
int BrowserUsesLadybirdEngine(void);
/// 1 when CEF is loaded, from launch to quit. Only then may CEF's functions run, whatever engine pages use now.
int BrowserUsesCEF(void);
/// The engine new pages open on, a BrowserEngine raw value: the launch engine at first, then the one the engine
/// setting switched to while the app runs (BrowserActivatePageEngine).
int BrowserActivePageEngine(void);
/// Moves the app's pages to `engine` (a BrowserEngine raw value) without a relaunch, loading Ladybird first when it
/// is not loaded yet. Returns 0 when this process cannot run that engine: CEF and the Chrome engine load only at
/// launch, and never both. Posts BrowserEngineChoice.activeEngineDidChangeNotification on a change.
int BrowserActivatePageEngine(int engine);
/// 1 when this process can switch its pages to `engine` (a BrowserEngine raw value) without a relaunch.
int BrowserCanActivatePageEngine(int engine);
/// Ends the app's run loop: CEF's or WebKit's, Chrome's orderly quit on the Chrome engine, or Ladybird's.
void BrowserStopApplicationLoop(void);
/// Ends CefRunMessageLoop the way CEF expects; does nothing without CEF.
void BrowserQuitCefMessageLoop(void);

#ifdef __OBJC__

#import <AppKit/AppKit.h>
#import <Foundation/Foundation.h>

typedef void (^BrowserPermissionCompletion)(BOOL granted);

BOOL BrowserLoadRuntimeConfiguration(NSString** framework_path,
                                     NSString** main_bundle_path,
                                     NSString** root_cache_path,
                                     NSString** cache_path);
/// The default profile's session folder, which holds OpenArc.sqlite.
NSString* BrowserSessionStoragePath(void);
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
/// Loads or reloads the unpacked extension in `extension_path` into the profile; answers {"id"}, or nil when
/// the profile's extensions aren't ready.
NSString* BrowserLoadUnpackedExtension(NSString* profile_path, NSString* extension_path);
/// {"state": "loading" | "loaded" | "error" | "none", "error", "version"} for the last load of that path.
NSString* BrowserCopyUnpackedExtensionStatusJSON(NSString* profile_path, NSString* extension_path);
/// Tells extensions which pages are the tabs of a window, as JSON:
/// [{browserId, index, active, pinned}].
void BrowserSetExtensionTabs(NSString* window_key, BOOL focused,
                             NSString* tabs_json);
/// `action` is 0 to select the tab and 1 to close it.
void BrowserSetExtensionTabActionHandler(void (^handler)(int browser_id,
                                                         int action));
/// 0: cannot translate, 1: started, 2: already in that language.
int BrowserTranslatePage(int browser_id, NSString* language);
void BrowserRevertTranslation(int browser_id);
/// 0: not translated, 1: translating, 2: translated.
int BrowserTranslationState(int browser_id);
/// The screen or window the next screen share captures, as "screen:1:0" or "window:9:0".
void BrowserSetNextDesktopMediaID(NSString* media_id);

#endif

#ifdef __cplusplus
}
#endif

#endif  // OPENARC_BROWSER_SWIFT_BRIDGE_H_
