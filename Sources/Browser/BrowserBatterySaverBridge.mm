#import "Browser/SwiftBridge.h"

#import "Browser/ChromeEngine/BrowserChromeEngine.h"
#import "Browser/ChromeEngine/BrowserChromeEngineMain.h"

void BrowserSetBatterySaverModeEnabled(BOOL enabled) {
  // The Chrome engine limits every page to 30 frames a second, on its main thread; WebKit and Ladybird have no such
  // switch.
  Class<BrowserChromeEngine> engine = BrowserChromeEngineClass();
  if ([(Class)engine respondsToSelector:@selector(setBatterySaverActive:)]) {
    dispatch_async(dispatch_get_main_queue(), ^{
      [engine setBatterySaverActive:enabled];
    });
  }
}
