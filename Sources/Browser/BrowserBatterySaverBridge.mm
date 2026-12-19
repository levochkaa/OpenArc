#import "Browser/SwiftBridge.h"

#import "Browser/ChromeEngine/BrowserChromeEngine.h"

void BrowserSetBatterySaverModeEnabled(BOOL enabled) {
  // The Chrome engine limits every page to 30 frames a second, on its main thread; WebKit and Ladybird have no such
  // switch. Its class is in the engine's framework, which the shell loads; nil where Chromium is not loaded.
  Class<BrowserChromeEngine> engine = NSClassFromString(@"OpenArcChromeEngine");
  if ([(Class)engine respondsToSelector:@selector(setBatterySaverActive:)]) {
    dispatch_async(dispatch_get_main_queue(), ^{
      [engine setBatterySaverActive:enabled];
    });
  }
}
