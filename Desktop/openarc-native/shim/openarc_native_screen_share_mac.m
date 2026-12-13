// The screen share picker for the shell's pages on macOS: the Mac app's own sheet (`BrowserScreenSharePicker`, found
// by its Objective-C name), with the window's tabs the shell lists. Everything here runs on the main thread.

#import <Cocoa/Cocoa.h>

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

@protocol OpenArcScreenShareTabBridge
- (instancetype)initWithMediaID:(NSString*)mediaID
                          title:(NSString*)title
                      urlString:(NSString*)urlString
               faviconURLString:(NSString*)faviconURLString;
- (void)setFaviconPNG:(NSData*)png;
@end

@protocol OpenArcScreenSharePickerBridge
- (instancetype)initWithWindow:(NSWindow*)window
                        origin:(NSString*)origin
                          tabs:(NSArray*)tabs
                    completion:(void (^)(NSString* _Nullable mediaID))completion;
- (void)present;
@end

typedef void (*OpenArcScreenShareDone)(void* context, const char* media_id);

// The pickers shown, kept until they answer.
static NSMutableSet* g_pickers;

/// Shows the picker over the window holding `view` for a page of `origin`, with `count` tabs: their source ids
/// (`tab:<n>`, handed back as chosen), titles, addresses and icons as PNG (NULL for none). `done` gets the chosen
/// source's id, or NULL when the person cancelled or the picker could not show; once.
void oa_screen_share_pick(void* view,
                          const char* origin,
                          const char* const* ids,
                          const char* const* titles,
                          const char* const* urls,
                          const uint8_t* const* icons,
                          const size_t* icon_sizes,
                          size_t count,
                          OpenArcScreenShareDone done,
                          void* context) {
  Class picker_class = NSClassFromString(@"BrowserScreenSharePicker");
  Class tab_class = NSClassFromString(@"BrowserScreenShareTab");
  NSWindow* window = ((__bridge NSView*)view).window;
  if (!picker_class || !tab_class || !window) {
    done(context, NULL);
    return;
  }
  NSMutableArray* tabs = [NSMutableArray arrayWithCapacity:count];
  for (size_t index = 0; index < count; index++) {
    id<OpenArcScreenShareTabBridge> tab = [[tab_class alloc]
        initWithMediaID:[NSString stringWithUTF8String:ids[index]]
                  title:[NSString stringWithUTF8String:titles[index]]
              urlString:[NSString stringWithUTF8String:urls[index]]
       faviconURLString:nil];
    if (icons[index] && icon_sizes[index]) {
      [tab setFaviconPNG:[NSData dataWithBytes:icons[index] length:icon_sizes[index]]];
    }
    [tabs addObject:tab];
  }
  if (!g_pickers) {
    g_pickers = [NSMutableSet set];
  }
  __block id picker = nil;
  picker = [(id<OpenArcScreenSharePickerBridge>)[picker_class alloc]
      initWithWindow:window
              origin:[NSString stringWithUTF8String:origin]
                tabs:tabs
          completion:^(NSString* mediaID) {
            done(context, mediaID.UTF8String);
            [g_pickers removeObject:picker];
            picker = nil;
          }];
  [g_pickers addObject:picker];
  [(id<OpenArcScreenSharePickerBridge>)picker present];
}
