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

static NSString* const kGPUIShellLibrary = @"libopenarc_desktop.dylib";

int BrowserShouldRunGPUIShell(int argc, char* argv[]) {
  for (int index = 1; index < argc; index++) {
    if (strcmp(argv[index], "--openarc-ui=gpui") == 0) {
      return 1;
    }
  }
  const char* environment = getenv("OPENARC_UI");
  return environment && strcmp(environment, "gpui") == 0;
}

int BrowserRunGPUIShell(int argc, char* argv[]) {
  @autoreleasepool {
    NSString* framework_path = nil;
    NSString* bundle_path = nil;
    NSString* root_cache = nil;
    NSString* cache = nil;
    if (!BrowserLoadRuntimeConfiguration(&framework_path, &bundle_path, &root_cache, &cache)) {
      return 1;
    }
    NSString* library = [[NSBundle.mainBundle.bundlePath
        stringByAppendingPathComponent:@"Contents/Frameworks"] stringByAppendingPathComponent:kGPUIShellLibrary];
    void* handle = dlopen(library.fileSystemRepresentation, RTLD_NOW | RTLD_LOCAL);
    if (!handle) {
      NSLog(@"The GPUI shell is not in this build (script/gpui_shell.sh stage adds it): %s", dlerror());
      return 1;
    }
    auto run = reinterpret_cast<OpenArcDesktopMain>(dlsym(handle, "openarc_desktop_main"));
    if (!run) {
      NSLog(@"%@ has no openarc_desktop_main", library);
      return 1;
    }
    // The shell runs on CEF or the Chrome engine; a launch asking for another engine runs on CEF.
    NSString* chrome_framework = nil;
    NSMutableArray<NSString*>* chrome_arguments = [NSMutableArray array];
    if ([BrowserEngineChoice currentLaunchEngine] == BrowserEngineChrome) {
      chrome_framework = [BrowserEngineChoice frameworkBinaryPathWithBundlePath:NSBundle.mainBundle.bundlePath
                                                                    fileManager:NSFileManager.defaultManager];
      [chrome_arguments addObjectsFromArray:[BrowserEngineChoice chromeArgumentsForUserDataPath:root_cache]];
    }
    std::vector<const char*> chrome_argv;
    for (NSString* argument in chrome_arguments) {
      chrome_argv.push_back(argument.UTF8String);
    }
    OpenArcDesktopPaths paths = {
        framework_path.fileSystemRepresentation,
        bundle_path.fileSystemRepresentation,
        root_cache.fileSystemRepresentation,
        cache.fileSystemRepresentation,
        BrowserSessionStoragePath().fileSystemRepresentation,
        chrome_framework.length > 0 ? chrome_framework.fileSystemRepresentation : nullptr,
        static_cast<int>(chrome_argv.size()),
        chrome_argv.data(),
    };
    return run(argc, argv, &paths);
  }
}
