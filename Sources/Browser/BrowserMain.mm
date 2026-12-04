#include "Shared/AppFactory.h"
#include "Shared/ClientManager.h"
#include "Shared/Main.h"

#import "Browser/ChromeEngine/BrowserChromeEngineMain.h"
#import "Browser/GPUIShell/BrowserGPUIShellMain.h"
#import "Browser/LadybirdEngine/BrowserLadybirdEngineMain.h"
#import "Browser/SwiftBridge.h"
#import "Browser/WebKit/BrowserWebKitEngineMain.h"
#import <Cocoa/Cocoa.h>

#include "include/cef_application_mac.h"
#include "include/wrapper/cef_helpers.h"
#include "include/wrapper/cef_library_loader.h"

@interface BrowserApplication : NSApplication <CefAppProtocol> {
 @private
  BOOL handlingSendEvent_;
}
@end

@implementation BrowserApplication
- (BOOL)isHandlingSendEvent {
  return handlingSendEvent_;
}

- (void)setHandlingSendEvent:(BOOL)handlingSendEvent {
  handlingSendEvent_ = handlingSendEvent;
}

- (void)sendEvent:(NSEvent*)event {
  CefScopedSendingEvent sending_event_scoper;
  [super sendEvent:event];
}

- (void)terminate:(id)sender {
  [super terminate:sender];
}
@end

namespace shared {

/// Earlier versions blocked ads with an extension Chromium added from a manifest in this
/// folder. The browser blocks them itself now; without the manifest, Chromium removes the
/// extension it added. A copy the user installed from the Web Store stays.
static void BrowserRemoveDefaultExtensionManifests(NSString* cache_root) {
  NSString* manifest = [[cache_root stringByAppendingPathComponent:@"External Extensions"]
      stringByAppendingPathComponent:@"ddkjiahejlhfcafbddmgiahcphecmpfh.json"];
  [NSFileManager.defaultManager removeItemAtPath:manifest error:nil];
}

/// Chromium calls an unnamed profile "Your Chromium" in its settings and menus. Naming
/// the default profile before Chromium reads Local State shows the app's name there; a name
/// the user chose stays.
static void BrowserNameDefaultProfile(NSString* cache_root) {
  NSString* path = [cache_root stringByAppendingPathComponent:@"Local State"];
  NSData* data = [NSData dataWithContentsOfFile:path];
  NSMutableDictionary* state = [NSMutableDictionary dictionary];
  if (data) {
    id parsed = [NSJSONSerialization JSONObjectWithData:data
                                                options:NSJSONReadingMutableContainers
                                                  error:nil];
    if (![parsed isKindOfClass:NSMutableDictionary.class]) {
      return;
    }
    state = parsed;
  }
  NSMutableDictionary* profile = state[@"profile"];
  if (![profile isKindOfClass:NSMutableDictionary.class]) {
    profile = [NSMutableDictionary dictionary];
    state[@"profile"] = profile;
  }
  NSMutableDictionary* info_cache = profile[@"info_cache"];
  if (![info_cache isKindOfClass:NSMutableDictionary.class]) {
    info_cache = [NSMutableDictionary dictionary];
    profile[@"info_cache"] = info_cache;
  }
  NSMutableDictionary* entry = info_cache[@"Default"];
  if (![entry isKindOfClass:NSMutableDictionary.class]) {
    entry = [NSMutableDictionary dictionary];
    info_cache[@"Default"] = entry;
  }
  if ([entry[@"is_using_default_name"] isEqual:@NO]) {
    return;
  }
  entry[@"name"] = @"Your OpenArc";
  entry[@"is_using_default_name"] = @NO;
  NSData* output = [NSJSONSerialization dataWithJSONObject:state options:0 error:nil];
  [output writeToFile:path atomically:YES];
}

/// The Chrome engine runs the whole process on Chrome's framework; CEF is never loaded then.
static int BrowserRunOnChromeEngine(int argc, char* argv[]) {
  @autoreleasepool {
    NSString* cache_root = nil;
    if (!BrowserLoadRuntimeConfiguration(nullptr, nullptr, &cache_root, nullptr)) {
      return 1;
    }
    BrowserRemoveDefaultExtensionManifests(cache_root);
    BrowserNameDefaultProfile(cache_root);
    return BrowserRunChromeEngine(argc, argv, cache_root);
  }
}

/// The Ladybird engine runs the whole process on Ladybird's libraries; no Chromium loads.
static int BrowserRunOnLadybirdEngine(int argc, char* argv[]) {
  @autoreleasepool {
    NSString* cache_root = nil;
    if (!BrowserLoadRuntimeConfiguration(nullptr, nullptr, &cache_root, nullptr)) {
      return 1;
    }
    return BrowserRunLadybirdEngine(argc, argv, cache_root);
  }
}

int main(int argc, char* argv[]) {
  // The GPUI shell is a second interface that brings its own engine setup (docs/gpui-shell.md).
  if (BrowserShouldRunGPUIShell(argc, argv)) {
    return BrowserRunGPUIShell(argc, argv);
  }
  // Runs while the engine loads, before a restored page can ask for the same.
  BrowserStartLaunchWarmup();
  if (BrowserShouldRunLadybirdEngine()) {
    return BrowserRunOnLadybirdEngine(argc, argv);
  }
  if (BrowserShouldRunWebKitEngine()) {
    return BrowserRunWebKitEngine(argc, argv);
  }
  if (BrowserShouldRunChromeEngine()) {
    return BrowserRunOnChromeEngine(argc, argv);
  }
  CefScopedLibraryLoader library_loader;
  if (!library_loader.LoadInMain()) {
    return 1;
  }
  BrowserMarkLaunchEngine(0);  // BrowserEngine.cef

  @autoreleasepool {
    CefMainArgs main_args(argc, argv);
    CefRefPtr<CefApp> app = CreateBrowserProcessApp();

    [BrowserApplication sharedApplication];

    ClientManager manager;
    CefSettings settings;
    settings.log_severity = LOGSEVERITY_INFO;

    NSString* framework_path = nil;
    NSString* bundle_path = nil;
    NSString* cache_root = nil;
    NSString* cache_path = nil;
    if (!BrowserLoadRuntimeConfiguration(&framework_path, &bundle_path,
                                         &cache_root, &cache_path)) {
      return 1;
    }

    // No browser_subprocess_path: with it Chromium starts every child process, renderers too, from that one
    // helper. Without it CEF picks "OpenArc Helper (Renderer).app" for renderers and the base helper, found
    // from main_bundle_path, for GPU and utility processes, so only the base helper needs the
    // disable-library-validation entitlement that loads the Widevine CDM, signed by another team
    // (script/sign_release_app.sh).
    CefString(&settings.framework_dir_path) =
        std::string(framework_path.UTF8String);
    CefString(&settings.main_bundle_path) =
        std::string(bundle_path.UTF8String);
    CefString(&settings.root_cache_path) =
        std::string(cache_root.UTF8String);
    CefString(&settings.cache_path) =
        std::string(cache_path.UTF8String);

    BrowserRemoveDefaultExtensionManifests(cache_root);
    BrowserNameDefaultProfile(cache_root);

    if (!CefInitialize(main_args, settings, app, nullptr)) {
      return 1;
    }

    BrowserCreateApplication();

    CefRunMessageLoop();
    BrowserPrepareApplicationForCefShutdown();
    CefShutdown();
  }

  return 0;
}

}  // namespace shared

int main(int argc, char* argv[]) {
  return shared::main(argc, argv);
}
