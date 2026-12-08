#import "Browser/ChromeEngine/BrowserChromeEngineMain.h"

#import <AppKit/AppKit.h>
#import <AuthenticationServices/AuthenticationServices.h>
#import <AVFoundation/AVFoundation.h>
#import <CoreMedia/CoreMedia.h>
#import <Sparkle/Sparkle.h>
#import <WebKit/WebKit.h>

#include <dlfcn.h>

#include <atomic>
#include <string>
#include <vector>

#import "Browser/BrowserSchemeHandlers.h"
#import "Browser/ChromeEngine/BrowserChromeEngine.h"
#import "Browser/LadybirdEngine/BrowserLadybirdEngine.h"
#import "Browser/LadybirdEngine/BrowserLadybirdEngineMain.h"
#import "Browser/SwiftBridge.h"
#import "Browser/WebKit/BrowserWebKitEngineMain.h"
#import "OpenArc-Swift.h"
#include "Shared/BrowserMediaMessages.h"
#include "Shared/BrowserProtectedMedia.h"

namespace {

bool gUsesChromeEngine = false;
// Settings › Protected Video › Play protected media in Chromium with FairPlay, read on the main thread.
std::atomic<bool> gProtectedVideoBridgeOn{false};

/// What the engine's renderers install the page scripts by, as CEF's renderer reads it for each page.
void SendPageBridgeSettings(Class<BrowserChromeEngine> engine) {
  NSUserDefaults* defaults = NSUserDefaults.standardUserDefaults;
  const BOOL on = [defaults boolForKey:@(shared::kProtectedMediaPreference)];
  gProtectedVideoBridgeOn = on;
  NSArray<NSString*>* origins = [defaults stringArrayForKey:@(shared::kProtectedVideoTestOriginsPreference)] ?: @[];
  [engine setProtectedVideoBridge:on testOrigins:origins safariUserAgent:@(shared::SafariUserAgent().c_str())];
}
// Chrome's framework, loaded for the whole process.
void* gChromeEngineHandle = nullptr;

/// The Chrome engine's openarc:// pages (setSchemePageProvider:): a shared page's Add to OpenArc button goes to
/// the app and stops the navigation, as CEF's tabs hand it over before loading; other addresses get the HTML CEF's
/// scheme handler serves.
NSString* SchemePage(NSString* urlString, NSInteger* statusCode) {
  NSString* host = [NSURLComponents componentsWithString:urlString].host.lowercaseString ?: @"";
  if ([host isEqualToString:@"share"]) {
    dispatch_async(dispatch_get_main_queue(), ^{
      [NSNotificationCenter.defaultCenter postNotificationName:BrowserShareLinkEvents.open
                                                        object:nil
                                                      userInfo:@{BrowserShareLinkEvents.urlKey : urlString}];
    });
    return nil;
  }
  int status_code = 200;
  const std::string html = browser::OpenArcSchemePageHTML(host.UTF8String, &status_code);
  *statusCode = status_code;
  return [NSString stringWithUTF8String:html.c_str()];
}

}  // namespace

int BrowserUsesChromeEngine(void) {
  return gUsesChromeEngine ? 1 : 0;
}

void* BrowserChromeEngineHandle(void) {
  return gUsesChromeEngine ? gChromeEngineHandle : nullptr;
}

Class<BrowserChromeEngine> BrowserChromeEngineClass(void) {
  if (!gUsesChromeEngine) {
    return nil;
  }
  return (Class<BrowserChromeEngine>)NSClassFromString(@"OpenArcChromeEngine");
}

int BrowserShouldRunChromeEngine(void) {
  return [BrowserEngineChoice currentLaunchEngine] == BrowserEngineChrome ? 1 : 0;
}

int BrowserRunChromeEngine(int argc, char* argv[], NSString* cache_root) {
  NSString* binary = [BrowserEngineChoice frameworkBinaryPathWithBundlePath:NSBundle.mainBundle.bundlePath
                                                                fileManager:NSFileManager.defaultManager];
  if (binary.length == 0) {
    return 1;
  }
  // Loaded for the whole process: Chrome's framework never unloads.
  void* handle = dlopen(binary.fileSystemRepresentation, RTLD_LAZY | RTLD_LOCAL | RTLD_FIRST);
  if (!handle) {
    NSLog(@"OpenArc: the Chrome engine did not load: %s", dlerror());
    return 1;
  }
  auto engine_main = reinterpret_cast<BrowserChromeEngineMainFunction>(
      dlsym(handle, BrowserEngineChoice.entryPointName.UTF8String));
  if (!engine_main) {
    NSLog(@"OpenArc: the Chrome engine has no entry point");
    return 1;
  }
  gUsesChromeEngine = true;
  gChromeEngineHandle = handle;
  BrowserMarkLaunchEngine(BrowserEngineChrome);
  // An engine built before setSchemePageProvider: shows no openarc:// pages of the app's own.
  Class<BrowserChromeEngine> engine = BrowserChromeEngineClass();
  if ([(Class)engine respondsToSelector:@selector(setSchemePageProvider:)]) {
    [engine setSchemePageProvider:^NSString*(NSString* urlString, NSInteger* statusCode) {
      return SchemePage(urlString, statusCode);
    }];
  }
  // The page scripts' settings, and Safari's user agent for the sites whose protected video the bridge plays, as
  // CEF's tabs send their requests.
  if ([(Class)engine respondsToSelector:@selector(setProtectedVideoBridge:testOrigins:safariUserAgent:)]) {
    SendPageBridgeSettings(engine);
    [NSNotificationCenter.defaultCenter addObserverForName:NSUserDefaultsDidChangeNotification
                                                    object:nil
                                                     queue:NSOperationQueue.mainQueue
                                                usingBlock:^(NSNotification*) {
                                                  SendPageBridgeSettings(engine);
                                                }];
  }
  if ([(Class)engine respondsToSelector:@selector(setUserAgentProvider:)]) {
    [engine setUserAgentProvider:^NSString*(NSString* urlString, NSString* frameURLString) {
      if (!gProtectedVideoBridgeOn || (!shared::NeedsSafariUserAgent(urlString.UTF8String) &&
                                       !shared::NeedsSafariUserAgent(frameURLString.UTF8String))) {
        return nil;
      }
      return @(shared::SafariUserAgent().c_str());
    }];
  }
  // Downloads go to the folder chosen in Settings, as on CEF, also after it changes.
  if ([(Class)engine respondsToSelector:@selector(setDownloadDirectory:)]) {
    __block NSString* directory = [BrowserDownloadLocation directoryPath];
    [engine setDownloadDirectory:directory];
    [NSNotificationCenter.defaultCenter addObserverForName:NSUserDefaultsDidChangeNotification
                                                    object:nil
                                                     queue:NSOperationQueue.mainQueue
                                                usingBlock:^(NSNotification*) {
                                                  NSString* current = [BrowserDownloadLocation directoryPath];
                                                  if (![current isEqualToString:directory]) {
                                                    directory = current;
                                                    [engine setDownloadDirectory:current];
                                                  }
                                                }];
  }
  // The built-in blocker, as CEF's tabs ask it for every request; an engine built before it blocks nothing.
  if ([(Class)engine respondsToSelector:@selector(setRequestFilter:)]) {
    [engine setRequestFilter:^BOOL(NSString* urlString, NSString* sourceURLString, NSString* documentURLString,
                                   NSInteger resourceType) {
      return [BrowserContentBlockingBridge shouldBlockRequest:urlString
                                              sourceURLString:sourceURLString
                                            documentURLString:documentURLString
                                                 resourceType:resourceType];
    }];
  }

  NSArray<NSString*>* arguments = [BrowserEngineChoice chromeArgumentsForUserDataPath:cache_root];
  // Chromium keeps argv for the whole process; never freed.
  auto* storage = new std::vector<std::string>();
  for (NSString* argument in arguments) {
    storage->push_back(argument.UTF8String);
  }
  auto* pointers = new std::vector<const char*>();
  for (const std::string& argument : *storage) {
    pointers->push_back(argument.c_str());
  }
  pointers->push_back(nullptr);
  (void)argc;
  (void)argv;
  return engine_main(static_cast<int>(storage->size()), pointers->data(), ^{
    BrowserCreateApplication();
    BrowserContextInitialized();
  });
}

void BrowserStopApplicationLoop(void) {
  const BOOL ladybird_runs_loop = BrowserLadybirdEngineLoaded() && !BrowserUsesCEF() && !gUsesChromeEngine &&
                                  [NSApp isKindOfClass:NSClassFromString(@"OpenArcLadybirdApplication")];
  if (ladybird_runs_loop) {
    // The app's windows and pages are put away by now; Ladybird stops its helpers and ends the loop.
    BrowserPrepareApplicationForCefShutdown();
    [BrowserLadybirdEngineClass() quit];
    return;
  }
  // Ladybird started beside the launch engine pauses its downloads; the launch engine ends the loop.
  [BrowserLadybirdEngineClass() quit];
  if (BrowserUsesCEF()) {
    // CefRunMessageLoop keeps Chromium alive until CefQuitMessageLoop lets go; a loop ended by -stop: left
    // that for CefShutdown, after Chromium's exit callbacks ran, and quitting crashed there.
    BrowserQuitCefMessageLoop();
    return;
  }
  if (!gUsesChromeEngine) {
    [NSApp stop:nil];
    // -stop: ends the loop after the next event; outside one, this event is it.
    [NSApp postEvent:[NSEvent otherEventWithType:NSEventTypeApplicationDefined
                                        location:NSZeroPoint
                                   modifierFlags:0
                                       timestamp:0
                                    windowNumber:0
                                         context:nil
                                         subtype:0
                                           data1:0
                                           data2:0]
             atStart:NO];
    return;
  }
  // The app's windows and pages are put away by now; Chrome closes its own and quits in order.
  BrowserPrepareApplicationForCefShutdown();
  [BrowserChromeEngineClass() quit];
}
