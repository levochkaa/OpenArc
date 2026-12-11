#import "Browser/SwiftBridge.h"

#import <AuthenticationServices/AuthenticationServices.h>

#import <Sparkle/Sparkle.h>

#import <AVFoundation/AVFoundation.h>
#import <CoreMedia/CoreMedia.h>
#import <WebKit/WebKit.h>

#import "Browser/ChromeEngine/BrowserChromeEngine.h"
#import "Browser/ChromeEngine/BrowserChromeEngineMain.h"
#import "OpenArc-Swift.h"

namespace {

BrowserApplicationController* gController = nil;
BOOL gHasPendingContextInitialization = NO;

}  // namespace

void BrowserStartLaunchWarmup(void) {
  [BrowserLaunchWarmup start];
}

void BrowserCreateApplication(void) {
  gController = [[BrowserApplicationController alloc] init];
  [(NSObject*)gController performSelectorOnMainThread:@selector(createApplication)
                                           withObject:nil
                                        waitUntilDone:NO];

  if (gHasPendingContextInitialization) {
    [(NSObject*)gController
        performSelectorOnMainThread:@selector(handleBrowserContextInitialized)
                         withObject:nil
                      waitUntilDone:NO];
  }
}

void BrowserContextInitialized(void) {
  gHasPendingContextInitialization = YES;

  if (gController == nil) {
    return;
  }

  [(NSObject*)gController
      performSelectorOnMainThread:@selector(handleBrowserContextInitialized)
                       withObject:nil
                    waitUntilDone:NO];
}

constexpr char kTraceCategories[] =
    "toplevel,benchmark,blink,cc,gpu,renderer.scheduler,v8,viz,disabled-by-default-devtools.timeline";

// Records through Chrome's tracing controller; nothing to record without Chromium.
int BrowserBeginTrace(void) {
  Class<BrowserChromeEngine> engine = BrowserChromeEngineClass();
  if (![(Class)engine respondsToSelector:@selector(beginTracingWithCategories:)]) {
    return 0;
  }
  return [engine beginTracingWithCategories:@(kTraceCategories)] ? 1 : 0;
}

int BrowserEndTrace(const char* path, void (^completion)(void)) {
  Class<BrowserChromeEngine> engine = BrowserChromeEngineClass();
  if (![(Class)engine respondsToSelector:@selector(endTracingToPath:completion:)]) {
    return 0;
  }
  return [engine endTracingToPath:@(path) completion:completion] ? 1 : 0;
}

void BrowserPrepareApplicationForEngineShutdown(void) {
  if (gController == nil) {
    return;
  }

  [gController prepareForEngineShutdown];
  gController = nil;
}

BOOL BrowserLoadRuntimeConfiguration(NSString** main_bundle_path,
                                     NSString** root_cache_path,
                                     NSString** cache_path) {
  BrowserRuntimeConfiguration* configuration =
      [BrowserRuntimeConfiguration currentConfiguration];
  if (!configuration) {
    return NO;
  }

  if (main_bundle_path) {
    *main_bundle_path = configuration.mainBundlePath;
  }
  if (root_cache_path) {
    *root_cache_path = configuration.rootCachePath;
  }
  if (cache_path) {
    *cache_path = configuration.cachePath;
  }

  return YES;
}

NSString* BrowserSessionStoragePath(void) {
  return [BrowserRuntimeConfiguration currentConfiguration].sessionStoragePath;
}

NSString* BrowserChromiumVersionString(void) {
  return [BrowserEngineChoice chromiumVersionWithBundlePath:NSBundle.mainBundle.bundlePath
                                                fileManager:NSFileManager.defaultManager];
}

void BrowserRequestNotificationPermission(NSString* origin,
                                          BrowserPermissionCompletion completion) {
  [BrowserPermissionController requestNotificationPermissionFor:origin
                                                    completion:completion];
}
