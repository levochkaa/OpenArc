#import "Browser/GPUIShell/BrowserGPUIShellMain.h"

#import <AppKit/AppKit.h>
#import <AuthenticationServices/AuthenticationServices.h>
#import <AVFoundation/AVFoundation.h>
#import <CoreMedia/CoreMedia.h>
#import <Foundation/Foundation.h>
#import <Sparkle/Sparkle.h>
#import <WebKit/WebKit.h>

#import "Browser/SwiftBridge.h"
// The generated header needs the frameworks above for the types it names.
#import "OpenArc-Swift.h"
#include <dlfcn.h>

#include <vector>

/// Mirrors OpenArcDesktopPaths in Desktop/openarc-desktop/src/lib.rs.
typedef struct OpenArcDesktopPaths {
  const char* framework_dir;
  const char* main_bundle;
  const char* root_cache;
  const char* cache;
  const char* session_directory;
  const char* chrome_framework;
  int chrome_argc;
  const char* const* chrome_argv;
} OpenArcDesktopPaths;

typedef int (*OpenArcDesktopMain)(int argc, const char* const* argv, const OpenArcDesktopPaths* paths);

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

int BrowserRunGPUIShell(int argc, char* argv[]) {
  @autoreleasepool {
    // The shell is the app's only interface: a bundle without its library, or one that does not load, cannot start.
    NSString* library = [BrowserInterfaceChoice libraryPathWithBundlePath:NSBundle.mainBundle.bundlePath];
    void* handle = dlopen(library.fileSystemRepresentation, RTLD_NOW | RTLD_LOCAL);
    if (!handle) {
      NSLog(@"OpenArc cannot start: its interface does not load: %s", dlerror());
      return 1;
    }
    auto run = reinterpret_cast<OpenArcDesktopMain>(dlsym(handle, "openarc_desktop_main"));
    if (!run) {
      NSLog(@"OpenArc cannot start: %@ has no openarc_desktop_main", library);
      return 1;
    }
    NSString* bundle_path = nil;
    NSString* root_cache = nil;
    NSString* cache = nil;
    if (!BrowserLoadRuntimeConfiguration(&bundle_path, &root_cache, &cache)) {
      return 1;
    }
    // The shell launches on the Chrome engine when it is this launch's engine, else on its own loop, where it
    // starts WebKit or Ladybird itself and no Chromium loads (BrowserInterfaceChoice.gpuiShellEngine).
    BrowserEngine engine = [BrowserInterfaceChoice currentGPUIShellEngine];
    NSString* chrome_framework = nil;
    NSMutableArray<NSString*>* chrome_arguments = [NSMutableArray array];
    if (engine == BrowserEngineChrome) {
      BrowserRemoveDefaultExtensionManifests(root_cache);
      BrowserNameDefaultProfile(root_cache);
      chrome_framework = [BrowserEngineChoice frameworkBinaryPathWithBundlePath:NSBundle.mainBundle.bundlePath
                                                                    fileManager:NSFileManager.defaultManager];
      [chrome_arguments addObjectsFromArray:[BrowserEngineChoice chromeArgumentsForUserDataPath:root_cache]];
    }
    std::vector<const char*> chrome_argv;
    for (NSString* argument in chrome_arguments) {
      chrome_argv.push_back(argument.UTF8String);
    }
    // framework_dir is no longer used; the shell leaves it unread.
    OpenArcDesktopPaths paths = {
        nullptr,
        bundle_path.fileSystemRepresentation,
        root_cache.fileSystemRepresentation,
        cache.fileSystemRepresentation,
        BrowserSessionStoragePath().fileSystemRepresentation,
        chrome_framework.length > 0 ? chrome_framework.fileSystemRepresentation : nullptr,
        static_cast<int>(chrome_argv.size()),
        chrome_argv.data(),
    };
    // A null chrome_framework selects GPUI's own loop. Leave the page engine argument intact:
    // Ladybird can run on that loop even in a bundle without Chrome.
    return run(argc, argv, &paths);
  }
}
