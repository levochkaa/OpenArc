#include "Shared/AppFactory.h"
#include "Shared/ClientManager.h"
#include "Shared/Main.h"

#import "Browser/ChromeEngine/BrowserChromeEngineMain.h"
#import "Browser/GPUIShell/BrowserGPUIShellMain.h"
#import "Browser/LadybirdEngine/BrowserLadybirdEngineMain.h"
#import "Browser/SwiftBridge.h"
#import "Browser/WebKit/BrowserWebKitEngineMain.h"
#import <Cocoa/Cocoa.h>
#include <objc/runtime.h>
#include <string.h>
#include <unistd.h>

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

/// `--parity-background`, only beside `--runtime-suffix=…`: a copy the parity run drives behind the person's apps
/// (docs/gpui-parity.md) never brings itself forward, and none of its panels takes the keyboard from the app in front.
/// AppKit, the Settings package and the GPUI shell activate the app in places of their own, and a non-activating
/// panel made key takes the person's typing without the app being active; so, for the whole process, activating it
/// does nothing and panels are made as ordinary ones, key only inside the copy, where the run's keys go; they stay
/// shown, as the copy is never the active app.
static void BrowserApplyParityBackground(int argc, char* argv[]) {
  BOOL background = NO;
  BOOL isolated = NO;
  for (int index = 1; index < argc; index++) {
    if (strcmp(argv[index], "--parity-background") == 0) {
      background = YES;
    } else if (strncmp(argv[index], "--runtime-suffix=", 17) == 0 && argv[index][17] != '\0') {
      isolated = YES;
    }
  }
  if (!background || !isolated) {
    return;
  }
  for (NSString* name in @[ @"activateIgnoringOtherApps:", @"activate" ]) {
    Method method = class_getInstanceMethod(NSApplication.class, NSSelectorFromString(name));
    if (method) {
      method_setImplementation(method, imp_implementationWithBlock(^(id, BOOL) {
                               }));
    }
  }
  Method running = class_getInstanceMethod(NSRunningApplication.class, @selector(activateWithOptions:));
  auto activate = reinterpret_cast<BOOL (*)(id, SEL, NSApplicationActivationOptions)>(
      method_getImplementation(running));
  method_setImplementation(running, imp_implementationWithBlock(
                                        ^BOOL(NSRunningApplication* app, NSApplicationActivationOptions options) {
                                          if (app.processIdentifier == getpid()) {
                                            return NO;
                                          }
                                          return activate(app, @selector(activateWithOptions:), options);
                                        }));
  // Each class's own initializer, once: NSPanel's, where it has one, and NSWindow's.
  NSMutableSet<NSValue*>* wrapped = [NSMutableSet set];
  for (Class window_class in @[ NSPanel.class, NSWindow.class ]) {
    SEL selector = @selector(initWithContentRect:styleMask:backing:defer:);
    Method method = class_getInstanceMethod(window_class, selector);
    if (!method || [wrapped containsObject:[NSValue valueWithPointer:method]]) {
      continue;
    }
    [wrapped addObject:[NSValue valueWithPointer:method]];
    auto initialize = reinterpret_cast<id (*)(id, SEL, NSRect, NSWindowStyleMask, NSBackingStoreType, BOOL)>(
        method_getImplementation(method));
    method_setImplementation(
        method, imp_implementationWithBlock(^id(id window, NSRect rect, NSWindowStyleMask style,
                                                NSBackingStoreType backing, BOOL defer) {
          NSWindow* made =
              initialize(window, selector, rect, style & ~NSWindowStyleMaskNonactivatingPanel, backing, defer);
          // A panel hides while its app is not active, which the copy never is.
          made.hidesOnDeactivate = NO;
          return made;
        }));
  }
  // The key window's screen, which `NSScreen.mainScreen` is while the app is active: where the copy's windows are
  // (the run's own display), not where the person types.
  Method main_screen = class_getClassMethod(NSScreen.class, @selector(mainScreen));
  auto main_screen_original = reinterpret_cast<NSScreen* (*)(id, SEL)>(method_getImplementation(main_screen));
  method_setImplementation(main_screen, imp_implementationWithBlock(^NSScreen*(id screen_class) {
                             for (NSWindow* window in NSApp.orderedWindows) {
                               if (window.isVisible && window.level == NSNormalWindowLevel && window.screen) {
                                 return window.screen;
                               }
                             }
                             return main_screen_original(screen_class, @selector(mainScreen));
                           }));
  Method set_hides = class_getInstanceMethod(NSWindow.class, @selector(setHidesOnDeactivate:));
  auto set_hides_original = reinterpret_cast<void (*)(id, SEL, BOOL)>(method_getImplementation(set_hides));
  method_setImplementation(set_hides, imp_implementationWithBlock(^(id window, BOOL) {
                             set_hides_original(window, @selector(setHidesOnDeactivate:), NO);
                           }));
  Method set_style = class_getInstanceMethod(NSWindow.class, @selector(setStyleMask:));
  auto set = reinterpret_cast<void (*)(id, SEL, NSWindowStyleMask)>(method_getImplementation(set_style));
  method_setImplementation(set_style, imp_implementationWithBlock(^(id window, NSWindowStyleMask style) {
                             set(window, @selector(setStyleMask:), style & ~NSWindowStyleMaskNonactivatingPanel);
                           }));
}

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
  BrowserApplyParityBackground(argc, argv);
  return shared::main(argc, argv);
}
