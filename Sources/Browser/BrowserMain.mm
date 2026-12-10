#include "Shared/AppFactory.h"
#include "Shared/ClientManager.h"
#include "Shared/Main.h"

#import "Browser/ChromeEngine/BrowserChromeEngineMain.h"
#import "Browser/GPUIShell/BrowserGPUIShellMain.h"
#import "Browser/LadybirdEngine/BrowserLadybirdEngineMain.h"
#import "Browser/SwiftBridge.h"
#import "Browser/WebKit/BrowserWebKitEngineMain.h"
#import <Cocoa/Cocoa.h>
#include <objc/message.h>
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

/// A parity copy's clipboard: what the process copies or pastes (AppKit, the GPUI shell and the engine, which all ask
/// `NSPasteboard` for the general pasteboard by `generalPasteboard` or `pasteboardWithName:`) goes to the pasteboard
/// `com.levochkaa.OpenArc.parity.<suffix>`, its find text to the same name with `.find`; the person's clipboard and
/// find text stay as they were. The run reads the copy's pasteboard by that name (`parity/pasteboard.swift`).
static void BrowserUseParityPasteboards(NSString* suffix) {
  NSString* general_name = [@"com.levochkaa.OpenArc.parity." stringByAppendingString:suffix];
  NSString* find_name = [general_name stringByAppendingString:@".find"];
  Method named = class_getClassMethod(NSPasteboard.class, @selector(pasteboardWithName:));
  auto named_original = reinterpret_cast<NSPasteboard* (*)(id, SEL, NSPasteboardName)>(method_getImplementation(named));
  method_setImplementation(named, imp_implementationWithBlock(^NSPasteboard*(id pasteboard_class, NSPasteboardName name) {
                             if ([name isEqualToString:NSPasteboardNameGeneral]) {
                               name = general_name;
                             } else if ([name isEqualToString:NSPasteboardNameFind]) {
                               name = find_name;
                             }
                             return named_original(pasteboard_class, @selector(pasteboardWithName:), name);
                           }));
  Method general = class_getClassMethod(NSPasteboard.class, @selector(generalPasteboard));
  method_setImplementation(general, imp_implementationWithBlock(^NSPasteboard*(id pasteboard_class) {
                             return named_original(pasteboard_class, @selector(pasteboardWithName:), general_name);
                           }));
}

/// `--parity-background`, only beside `--runtime-suffix=…` or `--web-app-bundle=…`: a copy the parity run drives behind
/// the person's apps (docs/gpui-parity.md) never brings itself forward, never touches the person's clipboard (it has a
/// pasteboard of its own, `BrowserUseParityPasteboards`), and none of its panels takes the keyboard from the app in
/// front.
/// AppKit, the Settings package and the GPUI shell activate the app in places of their own, and a non-activating
/// panel made key takes the person's typing without the app being active; so, for the whole process, activating it
/// does nothing and panels are made as ordinary ones, key only inside the copy, where the run's keys go; they stay
/// shown, as the copy is never the active app.
static void BrowserApplyParityBackground(int argc, char* argv[]) {
  BOOL background = NO;
  NSString* runtime_suffix = nil;
  NSString* web_app_bundle = nil;
  for (int index = 1; index < argc; index++) {
    if (strcmp(argv[index], "--parity-background") == 0) {
      background = YES;
    } else if (strncmp(argv[index], "--runtime-suffix=", 17) == 0 && argv[index][17] != '\0') {
      runtime_suffix = @(argv[index] + 17);
    } else if (strncmp(argv[index], "--web-app-bundle=", 17) == 0 && argv[index][17] != '\0') {
      web_app_bundle = @(argv[index] + 17);
    }
  }
  if (!background || (!runtime_suffix && !web_app_bundle)) {
    return;
  }
  BrowserUseParityPasteboards(runtime_suffix ?: web_app_bundle.lastPathComponent.stringByDeletingPathExtension);
  // A popover's glass shows its active look, as over the window with the keys in a person's use: the copy is never
  // the active app, so `NSPopover`'s window, which follows the window it points from, would show its inactive look,
  // lighter and more blurred, where the GPUI shell's popovers keep the active one.
  if (Class popover_window = NSClassFromString(@"_NSPopoverWindow")) {
    SEL active = NSSelectorFromString(@"_hasActiveAppearance");
    if (Method method = class_getInstanceMethod(popover_window, active)) {
      class_replaceMethod(popover_window, active, imp_implementationWithBlock(^BOOL(id) {
                            return YES;
                          }),
                          method_getTypeEncoding(method));
    }
  }
  // `OPENARC_PARITY_ALLOW_FRONT=1`: the run's steps that need the front (the real pointer, context menus) bring the
  // copy forward, so it activates and its panels take the keyboard as in a person's use; its windows still come on
  // screen on the run's own display only.
  const char* front_variable = getenv("OPENARC_PARITY_ALLOW_FRONT");
  const BOOL front_allowed = front_variable && strcmp(front_variable, "1") == 0;
  const NSWindowStyleMask stripped_style = front_allowed ? 0 : NSWindowStyleMaskNonactivatingPanel;
  // The run's display (`OPENARC_PARITY_DISPLAY`, a display id): a window rect on another display moves onto it, at
  // the same place in it, so the person never sees the window; one off every display stays where it is.
  const char* display_variable = getenv("OPENARC_PARITY_DISPLAY");
  CGDirectDisplayID parity_display = display_variable ? (CGDirectDisplayID)strtoul(display_variable, nullptr, 10) : 0;
  NSRect (^onto)(NSRect) = ^NSRect(NSRect frame) {
    if (!parity_display) {
      return frame;
    }
    NSScreen* target = nil;
    NSScreen* current = nil;
    for (NSScreen* screen in NSScreen.screens) {
      if ([screen.deviceDescription[@"NSScreenNumber"] unsignedIntValue] == parity_display) {
        target = screen;
      } else if (NSIntersectsRect(frame, screen.frame)) {
        current = screen;
      }
    }
    if (!target || !current || NSIntersectsRect(frame, target.frame)) {
      return frame;
    }
    NSRect area = target.frame;
    NSPoint origin = NSMakePoint(area.origin.x + frame.origin.x - current.frame.origin.x,
                                 area.origin.y + frame.origin.y - current.frame.origin.y);
    origin.x = MAX(area.origin.x, MIN(origin.x, NSMaxX(area) - frame.size.width));
    origin.y = MAX(area.origin.y, MIN(origin.y, NSMaxY(area) - frame.size.height));
    return NSMakeRect(origin.x, origin.y, frame.size.width, frame.size.height);
  };
  for (NSString* name in @[ @"activateIgnoringOtherApps:", @"activate" ]) {
    Method method = class_getInstanceMethod(NSApplication.class, NSSelectorFromString(name));
    if (method && !front_allowed) {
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
              initialize(window, selector, onto(rect), style & ~stripped_style, backing, defer);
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
  // The run's two copies open their video windows at one place; `OPENARC_PARITY_FLOATING_SLOT` (1, 2, …) puts this
  // copy's that many widths and 40 pt further left as it first shows, so neither covers the other and none moves
  // after it showed.
  const char* slot_variable = getenv("OPENARC_PARITY_FLOATING_SLOT");
  const long floating_slot = slot_variable ? strtol(slot_variable, nullptr, 10) : 0;
  static char shifted_key;
  // A window coming on screen, or moved, off the run's display goes onto it first.
  if (parity_display) {
    void (^place)(NSWindow*) = ^(NSWindow* window) {
      NSRect placed = onto(window.frame);
      // The engine's floating window of its own (the video window), not a panel over another window.
      if (floating_slot > 0 && !window.parentWindow && window.level >= NSFloatingWindowLevel &&
          [NSStringFromClass(window.class) containsString:@"NativeWidget"] && NSWidth(placed) >= 200 &&
          !objc_getAssociatedObject(window, &shifted_key)) {
        objc_setAssociatedObject(window, &shifted_key, @YES, OBJC_ASSOCIATION_RETAIN_NONATOMIC);
        placed.origin.x -= floating_slot * (NSWidth(placed) + 40);
        fprintf(stderr, "parity-background: floating window placed in slot %ld\n", floating_slot);
      }
      if (!NSEqualRects(placed, window.frame)) {
        [window setFrameOrigin:placed.origin];
      }
    };
    Method order = class_getInstanceMethod(NSWindow.class, @selector(orderWindow:relativeTo:));
    auto order_original = reinterpret_cast<void (*)(id, SEL, NSWindowOrderingMode, NSInteger)>(
        method_getImplementation(order));
    method_setImplementation(order, imp_implementationWithBlock(^(NSWindow* window, NSWindowOrderingMode mode,
                                                                  NSInteger other) {
                               if (mode != NSWindowOut && !window.isVisible) {
                                 place(window);
                               }
                               order_original(window, @selector(orderWindow:relativeTo:), mode, other);
                             }));
    // A window moved off the run's display (an interface restoring a saved frame on the main display) moves back.
    Method set_frame = class_getInstanceMethod(NSWindow.class, @selector(setFrame:display:));
    auto set_frame_original = reinterpret_cast<void (*)(id, SEL, NSRect, BOOL)>(method_getImplementation(set_frame));
    method_setImplementation(set_frame, imp_implementationWithBlock(^(NSWindow* window, NSRect frame, BOOL display) {
                               set_frame_original(window, @selector(setFrame:display:), frame, display);
                               if (window.isVisible) {
                                 place(window);
                               }
                             }));
    for (NSString* name in @[ @"orderFront:", @"orderBack:", @"makeKeyAndOrderFront:" ]) {
      SEL selector = NSSelectorFromString(name);
      Method method = class_getInstanceMethod(NSWindow.class, selector);
      auto original = reinterpret_cast<void (*)(id, SEL, id)>(method_getImplementation(method));
      method_setImplementation(method, imp_implementationWithBlock(^(NSWindow* window, id sender) {
                                 if (!window.isVisible) {
                                   place(window);
                                 }
                                 original(window, selector, sender);
                               }));
    }
    Method regardless = class_getInstanceMethod(NSWindow.class, @selector(orderFrontRegardless));
    auto regardless_original = reinterpret_cast<void (*)(id, SEL)>(method_getImplementation(regardless));
    method_setImplementation(regardless, imp_implementationWithBlock(^(NSWindow* window) {
                               if (!window.isVisible) {
                                 place(window);
                               }
                               regardless_original(window, @selector(orderFrontRegardless));
                             }));
  }
  // No Dock icon and no bouncing: an accessory app from before it finishes launching, whatever an interface asks
  // for, whose attention requests do nothing. What would have drawn attention or
  // activated the app is logged, for the run to report.
  Method policy = class_getInstanceMethod(NSApplication.class, @selector(setActivationPolicy:));
  auto policy_original = reinterpret_cast<BOOL (*)(id, SEL, NSApplicationActivationPolicy)>(
      method_getImplementation(policy));
  method_setImplementation(policy, imp_implementationWithBlock(^BOOL(id app, NSApplicationActivationPolicy) {
                             return policy_original(app, @selector(setActivationPolicy:),
                                                    NSApplicationActivationPolicyAccessory);
                           }));
  Method finish = class_getInstanceMethod(NSApplication.class, @selector(finishLaunching));
  auto finish_original = reinterpret_cast<void (*)(id, SEL)>(method_getImplementation(finish));
  method_setImplementation(finish, imp_implementationWithBlock(^(NSApplication* app) {
                             policy_original(app, @selector(setActivationPolicy:),
                                             NSApplicationActivationPolicyAccessory);
                             finish_original(app, @selector(finishLaunching));
                           }));
  Method attention = class_getInstanceMethod(NSApplication.class, @selector(requestUserAttention:));
  method_setImplementation(attention, imp_implementationWithBlock(^NSInteger(id, NSRequestUserAttentionType) {
                             fprintf(stderr, "parity-background: attention requested\n");
                             return 0;
                           }));
  // AppKit's own activation requests, as the launch's open event makes (`_activateUsingEvent:…`), all go through
  // `_activateWithInfo:`: they are dropped there.
  Method activate_with_info = class_getInstanceMethod(NSApplication.class, NSSelectorFromString(@"_activateWithInfo:"));
  if (activate_with_info && !front_allowed) {
    method_setImplementation(activate_with_info, imp_implementationWithBlock(^BOOL(id, id) {
                               fprintf(stderr, "parity-background: activation request stopped\n");
                               return NO;
                             }));
  }
  // Anything that still activates it (a modal session, a system panel, a click) is undone at once. A click from
  // another process activates the app only for AppKit: the system keeps the app in front where it was, so no
  // deactivation follows and AppKit goes on taking the app for active (its next window then becomes key as a window
  // closes, as in an app in use). Once the activation is through, AppKit learns it is not.
  [NSNotificationCenter.defaultCenter
      addObserverForName:NSApplicationDidBecomeActiveNotification
                  object:nil
                   queue:nil
              usingBlock:^(NSNotification*) {
                if (front_allowed) {
                  return;
                }
                fprintf(stderr, "parity-background: activated, deactivating\n");
                [NSApp deactivate];
                dispatch_async(dispatch_get_main_queue(), ^{
                  SEL set_active = NSSelectorFromString(@"setIsActive:");
                  if (NSApp.isActive &&
                      NSWorkspace.sharedWorkspace.frontmostApplication.processIdentifier != getpid() &&
                      [NSApp respondsToSelector:set_active]) {
                    reinterpret_cast<void (*)(id, SEL, BOOL)>(objc_msgSend)(NSApp, set_active, NO);
                  }
                });
              }];
  Method set_hides = class_getInstanceMethod(NSWindow.class, @selector(setHidesOnDeactivate:));
  auto set_hides_original = reinterpret_cast<void (*)(id, SEL, BOOL)>(method_getImplementation(set_hides));
  method_setImplementation(set_hides, imp_implementationWithBlock(^(id window, BOOL) {
                             set_hides_original(window, @selector(setHidesOnDeactivate:), NO);
                           }));
  // The same for the initializer that names a screen, which GPUI uses.
  NSMutableSet<NSValue*>* wrapped_screen = [NSMutableSet set];
  for (Class window_class in @[ NSPanel.class, NSWindow.class ]) {
    SEL selector = @selector(initWithContentRect:styleMask:backing:defer:screen:);
    Method method = class_getInstanceMethod(window_class, selector);
    if (!method || [wrapped_screen containsObject:[NSValue valueWithPointer:method]]) {
      continue;
    }
    [wrapped_screen addObject:[NSValue valueWithPointer:method]];
    auto initialize = reinterpret_cast<id (*)(id, SEL, NSRect, NSWindowStyleMask, NSBackingStoreType, BOOL, NSScreen*)>(
        method_getImplementation(method));
    method_setImplementation(
        method, imp_implementationWithBlock(^id(id window, NSRect rect, NSWindowStyleMask style,
                                                NSBackingStoreType backing, BOOL defer, NSScreen* screen) {
          // The rect counts from the screen's corner: on the run's display it takes that screen.
          NSRect placed = onto(rect);
          NSScreen* on = screen;
          for (NSScreen* candidate in NSScreen.screens) {
            if (!NSEqualRects(placed, rect) && NSContainsRect(candidate.frame, placed)) {
              on = candidate;
            }
          }
          NSWindow* made = initialize(window, selector, placed, style & ~stripped_style, backing,
                                      defer, on);
          made.hidesOnDeactivate = NO;
          return made;
        }));
  }
  Method set_style = class_getInstanceMethod(NSWindow.class, @selector(setStyleMask:));
  auto set = reinterpret_cast<void (*)(id, SEL, NSWindowStyleMask)>(method_getImplementation(set_style));
  method_setImplementation(set_style, imp_implementationWithBlock(^(id window, NSWindowStyleMask style) {
                             set(window, @selector(setStyleMask:), style & ~stripped_style);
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
  if (BrowserShouldRunGPUIShell()) {
    int code = BrowserRunGPUIShell(argc, argv);
    if (code != BROWSER_GPUI_SHELL_NOT_LOADED) {
      return code;
    }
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
