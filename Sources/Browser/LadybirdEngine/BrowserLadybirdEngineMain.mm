#import "Browser/LadybirdEngine/BrowserLadybirdEngineMain.h"

#import <AppKit/AppKit.h>
#import <AuthenticationServices/AuthenticationServices.h>
#import <AVFoundation/AVFoundation.h>
#import <CoreMedia/CoreMedia.h>
#import <Sparkle/Sparkle.h>
#import <WebKit/WebKit.h>

#include <dlfcn.h>

#include <string>
#include <vector>

#import "Browser/LadybirdEngine/BrowserLadybirdEngine.h"
#import "Browser/SwiftBridge.h"
#import "Browser/WebKit/BrowserWebKitEngineMain.h"
#import "OpenArc-Swift.h"

namespace {

bool gLadybirdLoaded = false;

/// Ladybird's entry into a process another engine runs (OpenArcLadybirdEngineStart in the framework).
typedef int (*LadybirdEngineStartFunction)(int argc, const char* _Nonnull* _Nonnull argv, const char* _Nonnull data_path);

/// Ladybird's openarc:// pages (setSchemePageProvider:): a shared page's Add to OpenArc button goes to the app and
/// stops the navigation; other addresses get the pages WebKit gets when the app runs on it alone.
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
  if ([BrowserWebKitInternalPages takeAppAddress:urlString]) {
    return nil;
  }
  return [BrowserWebKitInternalPages ladybirdPageHTMLForURLString:urlString statusCode:statusCode];
}

}  // namespace

int BrowserLadybirdEngineLoaded(void) {
  return gLadybirdLoaded ? 1 : 0;
}

Class<BrowserLadybirdEngine> BrowserLadybirdEngineClass(void) {
  if (!gLadybirdLoaded) {
    return nil;
  }
  return (Class<BrowserLadybirdEngine>)NSClassFromString(@"OpenArcLadybirdEngine");
}

NSString* BrowserLadybirdVersionString(void) {
  return [BrowserLadybirdEngineClass() ladybirdVersion];
}

NSInteger BrowserLadybirdImportCookies(NSArray<NSDictionary<NSString*, id>*>* cookies) {
  return [BrowserLadybirdEngineClass() importCookies:cookies];
}

int BrowserShouldRunLadybirdEngine(void) {
  return [BrowserEngineChoice currentLaunchEngine] == BrowserEngineLadybird ? 1 : 0;
}

namespace {

/// The framework, loaded for the whole process: Ladybird's libraries never unload.
void* OpenLadybirdFramework(void) {
  NSString* binary = [BrowserEngineChoice ladybirdFrameworkBinaryPathWithBundlePath:NSBundle.mainBundle.bundlePath
                                                                        fileManager:NSFileManager.defaultManager];
  if (binary.length == 0) {
    return nullptr;
  }
  void* handle = dlopen(binary.fileSystemRepresentation, RTLD_LAZY | RTLD_LOCAL | RTLD_FIRST);
  if (!handle) {
    NSLog(@"OpenArc: the Ladybird engine did not load: %s", dlerror());
  }
  return handle;
}

/// Ladybird parses its own switches; the app's (the engine choice, AppKit's -NS… defaults) stay out. Ladybird keeps
/// argv for the whole process, so it is never freed.
std::vector<const char*>* LadybirdArguments(NSArray<NSString*>* launch_arguments) {
  auto* kept = new std::vector<std::string>();
  kept->push_back(launch_arguments.firstObject.UTF8String ?: "OpenArc");
  for (NSUInteger i = 1; i < launch_arguments.count; ++i) {
    const std::string argument = launch_arguments[i].UTF8String ?: "";
    if (argument.rfind("--ladybird-", 0) == 0) {
      kept->push_back("--" + argument.substr(strlen("--ladybird-")));
    }
  }
  auto* pointers = new std::vector<const char*>();
  for (const std::string& argument : *kept) {
    pointers->push_back(argument.c_str());
  }
  pointers->push_back(nullptr);
  return pointers;
}

NSString* LadybirdDataPath(NSString* cache_root) {
  NSString* data_path = [BrowserEngineChoice ladybirdDataPathForCacheRoot:cache_root];
  [NSFileManager.defaultManager createDirectoryAtPath:data_path withIntermediateDirectories:YES attributes:nil error:nil];
  return data_path;
}

void ProvideSchemePages(void) {
  [BrowserLadybirdEngineClass() setSchemePageProvider:^NSString*(NSString* urlString, NSInteger* statusCode) {
    return SchemePage(urlString, statusCode);
  }];
}

/// Downloads go to the folder chosen in Settings and the built-in blocker blocks on Ladybird's pages, also after either
/// changes, as on the other engines. An engine built before either takes the Downloads folder and blocks nothing.
void FollowAppSettings(void) {
  Class<BrowserLadybirdEngine> engine = BrowserLadybirdEngineClass();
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
  if ([(Class)engine respondsToSelector:@selector(setContentBlockerLists:disabledSites:)]) {
    [BrowserLadybirdContentBlocking follow:^(NSDictionary<NSString*, NSString*>* lists, NSArray<NSString*>* sites) {
      [engine setContentBlockerLists:lists disabledSites:sites];
    }];
  }
}

}  // namespace

int BrowserLoadLadybirdEngine(void) {
  if (gLadybirdLoaded) {
    return 1;
  }
  NSString* cache_root = nil;
  if (!BrowserLoadRuntimeConfiguration(nullptr, nullptr, &cache_root, nullptr)) {
    return 0;
  }
  void* handle = OpenLadybirdFramework();
  if (!handle) {
    return 0;
  }
  auto engine_start = reinterpret_cast<LadybirdEngineStartFunction>(dlsym(handle, "OpenArcLadybirdEngineStart"));
  if (!engine_start) {
    NSLog(@"OpenArc: this Ladybird engine starts only at launch");
    return 0;
  }
  NSString* data_path = LadybirdDataPath(cache_root);
  // The class methods answer before the application starts; the scheme pages must be there for the first page.
  gLadybirdLoaded = true;
  ProvideSchemePages();
  std::vector<const char*>* arguments = LadybirdArguments(NSProcessInfo.processInfo.arguments);
  if (engine_start(static_cast<int>(arguments->size() - 1), arguments->data(), data_path.fileSystemRepresentation) != 0) {
    gLadybirdLoaded = false;
    return 0;
  }
  FollowAppSettings();
  return 1;
}

int BrowserRunLadybirdEngine(int argc, char* argv[], NSString* cache_root) {
  void* handle = OpenLadybirdFramework();
  if (!handle) {
    return 1;
  }
  auto engine_main = reinterpret_cast<BrowserLadybirdEngineMainFunction>(
      dlsym(handle, BrowserEngineChoice.ladybirdEntryPointName.UTF8String));
  if (!engine_main) {
    NSLog(@"OpenArc: the Ladybird engine has no entry point");
    return 1;
  }
  BrowserMarkLaunchEngine(BrowserEngineLadybird);
  gLadybirdLoaded = true;
  ProvideSchemePages();

  NSString* data_path = LadybirdDataPath(cache_root);
  NSMutableArray<NSString*>* launch_arguments = [NSMutableArray array];
  for (int i = 0; i < argc; ++i) {
    [launch_arguments addObject:@(argv[i])];
  }
  std::vector<const char*>* arguments = LadybirdArguments(launch_arguments);
  return engine_main(static_cast<int>(arguments->size() - 1), arguments->data(), data_path.fileSystemRepresentation, ^{
    BrowserCreateApplication();
    BrowserContextInitialized();
    FollowAppSettings();
  });
}
