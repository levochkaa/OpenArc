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
#include <string.h>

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

int BrowserShouldRunGPUIShell(void) {
  return [BrowserInterfaceChoice currentLaunchInterface] == BrowserInterfaceGpui ? 1 : 0;
}

int BrowserRunGPUIShell(int argc, char* argv[]) {
  @autoreleasepool {
    // Nothing has started yet: a library that does not load leaves the launch to AppKit.
    NSString* library = [BrowserInterfaceChoice libraryPathWithBundlePath:NSBundle.mainBundle.bundlePath];
    void* handle = dlopen(library.fileSystemRepresentation, RTLD_NOW | RTLD_LOCAL);
    if (!handle) {
      NSLog(@"The GPUI shell does not load, starting AppKit: %s", dlerror());
      return BROWSER_GPUI_SHELL_NOT_LOADED;
    }
    auto run = reinterpret_cast<OpenArcDesktopMain>(dlsym(handle, "openarc_desktop_main"));
    if (!run) {
      NSLog(@"%@ has no openarc_desktop_main, starting AppKit", library);
      return BROWSER_GPUI_SHELL_NOT_LOADED;
    }
    NSString* bundle_path = nil;
    NSString* root_cache = nil;
    NSString* cache = nil;
    if (!BrowserLoadRuntimeConfiguration(&bundle_path, &root_cache, &cache)) {
      return 1;
    }
    // The shell launches on the Chrome engine, or on WebKit for --openarc-engine=webkit or a bundle without
    // Chromium (BrowserInterfaceChoice.gpuiShellEngine); it starts a WebKit or Ladybird choice itself.
    BrowserEngine engine = [BrowserInterfaceChoice currentGPUIShellEngine];
    std::vector<char*> shell_argv(argv, argv + argc);
    static char webkit_argument[] = "--openarc-engine=webkit";
    if (engine == BrowserEngineWebKit) {
      bool asked = false;
      for (int index = 1; index < argc; index++) {
        asked = asked || strcmp(argv[index], webkit_argument) == 0;
      }
      if (!asked) {
        shell_argv.push_back(webkit_argument);
      }
    }
    NSString* chrome_framework = nil;
    NSMutableArray<NSString*>* chrome_arguments = [NSMutableArray array];
    if (engine == BrowserEngineChrome) {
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
    return run(static_cast<int>(shell_argv.size()), shell_argv.data(), &paths);
  }
}
