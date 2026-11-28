#import "Browser/WebKit/BrowserWebKitEngineMain.h"

#import <AppKit/AppKit.h>
#import <AuthenticationServices/AuthenticationServices.h>
#import <AVFoundation/AVFoundation.h>
#import <CoreMedia/CoreMedia.h>
#import <Sparkle/Sparkle.h>
#import <WebKit/WebKit.h>

#import "Browser/LadybirdEngine/BrowserLadybirdEngineMain.h"
#import "Browser/SwiftBridge.h"
#import "OpenArc-Swift.h"

namespace {

bool gCEFLoaded = false;
// The engine new pages open on: the launch engine, until the engine setting moves the app to another one.
BrowserEngine gActivePageEngine = BrowserEngineCef;

}  // namespace

void BrowserMarkLaunchEngine(int raw_engine) {
  gActivePageEngine = static_cast<BrowserEngine>(raw_engine);
  gCEFLoaded = gActivePageEngine == BrowserEngineCef;
}

int BrowserUsesWebKitEngine(void) {
  return gActivePageEngine == BrowserEngineWebKit ? 1 : 0;
}

int BrowserUsesLadybirdEngine(void) {
  return gActivePageEngine == BrowserEngineLadybird ? 1 : 0;
}

int BrowserUsesCEF(void) {
  return gCEFLoaded ? 1 : 0;
}

int BrowserActivePageEngine(void) {
  return static_cast<int>(gActivePageEngine);
}

int BrowserCanActivatePageEngine(int raw_engine) {
  switch (static_cast<BrowserEngine>(raw_engine)) {
    case BrowserEngineWebKit:
      return 1;
    case BrowserEngineCef:
      return gCEFLoaded ? 1 : 0;
    case BrowserEngineChrome:
      return BrowserUsesChromeEngine();
    case BrowserEngineLadybird:
      return BrowserLadybirdEngineLoaded() || BrowserEngineChoice.isLadybirdEngineAvailable ? 1 : 0;
  }
  return 0;
}

int BrowserActivatePageEngine(int raw_engine) {
  const BrowserEngine engine = static_cast<BrowserEngine>(raw_engine);
  if (!BrowserCanActivatePageEngine(raw_engine)) {
    return 0;
  }
  if (engine == gActivePageEngine) {
    return 1;
  }
  if (engine == BrowserEngineLadybird && !BrowserLoadLadybirdEngine()) {
    return 0;
  }
  gActivePageEngine = engine;
  [NSNotificationCenter.defaultCenter postNotificationName:BrowserEngineChoice.activeEngineDidChangeNotification
                                                    object:nil];
  return 1;
}

int BrowserShouldRunWebKitEngine(void) {
  return [BrowserEngineChoice currentLaunchEngine] == BrowserEngineWebKit ? 1 : 0;
}

int BrowserRunWebKitEngine(int argc, char* argv[]) {
  (void)argc;
  (void)argv;
  BrowserMarkLaunchEngine(BrowserEngineWebKit);
  @autoreleasepool {
    [NSApplication sharedApplication];
    // WebKit needs no engine start-up: the app is ready as soon as it exists.
    BrowserCreateApplication();
    BrowserContextInitialized();
    [NSApp run];
    BrowserPrepareApplicationForCefShutdown();
  }
  return 0;
}
