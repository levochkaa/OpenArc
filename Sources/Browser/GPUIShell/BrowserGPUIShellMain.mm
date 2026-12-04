#import "Browser/GPUIShell/BrowserGPUIShellMain.h"

#import "Browser/SwiftBridge.h"

#import <Foundation/Foundation.h>
#include <dlfcn.h>
#include <string.h>

/// Mirrors OpenArcDesktopPaths in Desktop/openarc-desktop/src/lib.rs.
typedef struct OpenArcDesktopPaths {
  const char* framework_dir;
  const char* main_bundle;
  const char* root_cache;
  const char* cache;
  const char* session_directory;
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
    OpenArcDesktopPaths paths = {
        framework_path.fileSystemRepresentation,
        bundle_path.fileSystemRepresentation,
        root_cache.fileSystemRepresentation,
        cache.fileSystemRepresentation,
        BrowserSessionStoragePath().fileSystemRepresentation,
    };
    return run(argc, argv, &paths);
  }
}
