// The views a page sits in inside a GPUI window on macOS, for any engine.

#import <Cocoa/Cocoa.h>
#import "openarc_native_alert_mac.h"
#import <ImageIO/ImageIO.h>
#import <QuickLookThumbnailing/QuickLookThumbnailing.h>
#import <Quartz/Quartz.h>
#import <QuartzCore/QuartzCore.h>
#import <SecurityInterface/SFCertificatePanel.h>
#import <UniformTypeIdentifiers/UniformTypeIdentifiers.h>
#import <objc/message.h>
#import <objc/runtime.h>

/// Holds one page's view in a GPUI window. GPUI makes it first responder when the page should have keyboard
/// input; it then gives first responder to the page's own view, the deepest one inside that takes it, as a click
/// on the page would.
@interface OpenArcPageContainerView : NSView
@end

@implementation OpenArcPageContainerView {
  NSRect _placed;
  BOOL _trailing;
}

- (instancetype)initWithFrame:(NSRect)frame {
  if ((self = [super initWithFrame:frame])) {
    self.autoresizesSubviews = YES;
  }
  return self;
}

/// A page draws a new width a few frames late. The edge that stays still in the window is the one the older frame
/// keeps to meanwhile: the right one while the sidebar moves the left, the left one otherwise. The Chrome engine
/// reads it in `display_ca_layer_tree.mm`.
- (void)setFrame:(NSRect)frame {
  NSView* parent = self.superview;
  if (parent && self.window) {
    NSRect placed = [parent convertRect:frame toView:nil];
    BOOL leftMoves = fabs(NSMinX(placed) - NSMinX(_placed)) > 0.25;
    BOOL rightMoves = fabs(NSMaxX(placed) - NSMaxX(_placed)) > 0.25;
    if (leftMoves != rightMoves && leftMoves != _trailing) {
      _trailing = leftMoves;
      self.wantsLayer = YES;
      self.clipsToBounds = YES;
      [self.layer setValue:@(_trailing) forKey:@"openArcTrailingContents"];
    }
    _placed = placed;
  }
  [super setFrame:frame];
}

static NSView* KeyViewInside(NSView* view) {
  for (NSView* subview in view.subviews) {
    if (subview.hidden) {
      continue;
    }
    NSView* inside = KeyViewInside(subview);
    if (inside) {
      return inside;
    }
    if (subview.acceptsFirstResponder) {
      return subview;
    }
  }
  return nil;
}

- (BOOL)acceptsFirstResponder {
  return KeyViewInside(self) != nil;
}

- (BOOL)becomeFirstResponder {
  // AppKit is inside -makeFirstResponder: now; the page's view asks for the next one.
  __weak OpenArcPageContainerView* weakSelf = self;
  dispatch_async(dispatch_get_main_queue(), ^{
    OpenArcPageContainerView* container = weakSelf;
    NSView* target = container ? KeyViewInside(container) : nil;
    if (target && container.window.firstResponder == container) {
      [container.window makeFirstResponder:target];
    }
  });
  return YES;
}

@end

void* oa_native_page_container_create(void) {
  OpenArcPageContainerView* view = [[OpenArcPageContainerView alloc] initWithFrame:NSMakeRect(0, 0, 800, 600)];
  return (__bridge_retained void*)view;
}

/// Puts an engine's page view into a container, filling it.
void oa_native_page_container_embed(void* container, void* page_view) {
  NSView* parent = (__bridge NSView*)container;
  NSView* view = (__bridge NSView*)page_view;
  [view removeFromSuperview];
  view.frame = parent.bounds;
  view.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
  [parent addSubview:view];
}

/// Fits the views an engine put into a container to it.
void oa_native_page_container_fit(void* container) {
  NSView* parent = (__bridge NSView*)container;
  for (NSView* view in parent.subviews) {
    view.frame = parent.bounds;
    view.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
  }
}

void oa_native_release_view(void* view) {
  if (view) {
    CFRelease(view);
  }
}

static NSWindowOcclusionState AlwaysVisibleOcclusionState(__unused id self, __unused SEL _cmd) {
  return NSWindowOcclusionStateVisible;
}

/// Puts the window of `view` behind every other window without activating the app (`--no-activate`). It stands
/// for a window a person looks at, so GPUI and the engine keep drawing it while other apps' windows cover it, as
/// the AppKit window does.
static BOOL OpenArcDrawsCovered = NO;

/// Keeps GPUI drawing the window while other windows cover it, as AppKit draws a covered window's changes.
static void OpenArcKeepDrawingCovered(NSWindow* window) {
  const char* types = [[NSString stringWithFormat:@"%s@:", @encode(NSWindowOcclusionState)] UTF8String];
  class_replaceMethod(object_getClass(window), @selector(occlusionState), (IMP)AlwaysVisibleOcclusionState, types);
}

void oa_native_order_window_back(void* view) {
  NSWindow* window = ((__bridge NSView*)view).window;
  OpenArcKeepDrawingCovered(window);
  OpenArcDrawsCovered = YES;
  [window orderBack:nil];
}

/// How much of a rectangle of the window of `view` (points from the window's top left) the frontmost app's windows
/// cover, 0 to 1; 0 while this app is the frontmost one. AppKit calls a window visible while any strip of it shows.
/// Other apps' windows do not count: a transparent overlay over the whole screen looks like any other window here.
double oa_native_covered_by_front_app(void* view, double x, double y, double width, double height) {
  NSWindow* window = ((__bridge NSView*)view).window;
  NSRunningApplication* front = NSWorkspace.sharedWorkspace.frontmostApplication;
  if (window == nil || front == nil || width <= 0 || height <= 0 ||
      front.processIdentifier == NSProcessInfo.processInfo.processIdentifier) {
    return 0;
  }
  // The window list measures from the main display's top left, AppKit from its bottom left.
  CGFloat top = NSMaxY(NSScreen.screens.firstObject.frame) - NSMaxY(window.frame);
  CGRect frame = CGRectMake(NSMinX(window.frame) + x, top + y, width, height);
  NSArray<NSDictionary*>* above = CFBridgingRelease(CGWindowListCopyWindowInfo(
      kCGWindowListOptionOnScreenAboveWindow | kCGWindowListExcludeDesktopElements, (CGWindowID)window.windowNumber));
  NSMutableArray<NSValue*>* covers = [NSMutableArray array];
  for (NSDictionary* info in above) {
    CGRect bounds = CGRectZero;
    if ([info[(id)kCGWindowOwnerPID] intValue] == front.processIdentifier &&
        [info[(id)kCGWindowLayer] intValue] == 0 && [info[(id)kCGWindowAlpha] doubleValue] > 0 &&
        CGRectMakeWithDictionaryRepresentation((__bridge CFDictionaryRef)info[(id)kCGWindowBounds], &bounds)) {
      [covers addObject:[NSValue valueWithRect:bounds]];
    }
  }
  // Windows overlap, so count points of a grid instead of adding areas.
  const int kSteps = 16;
  int covered = 0;
  for (int row = 0; row < kSteps; row++) {
    for (int column = 0; column < kSteps; column++) {
      CGPoint point = CGPointMake(CGRectGetMinX(frame) + (column + 0.5) * width / kSteps,
                                  CGRectGetMinY(frame) + (row + 0.5) * height / kSteps);
      for (NSValue* cover in covers) {
        if (CGRectContainsPoint(cover.rectValue, point)) {
          covered++;
          break;
        }
      }
    }
  }
  return (double)covered / (kSteps * kSteps);
}

/// Whether nobody can look at the screen: it is locked, or the main display sleeps.
bool oa_native_screen_away(void) {
  NSDictionary* session = CFBridgingRelease(CGSessionCopyCurrentDictionary());
  return [session[@"CGSSessionScreenIsLocked"] boolValue] || CGDisplayIsAsleep(CGMainDisplayID());
}

/// The app's appearance as Settings ▸ Appearance keeps it ("system", "light" or "dark"), on the app and its windows,
/// as the Mac app's `applyAppearancePreference`.
void oa_native_set_app_appearance(const char* preference) {
  NSString* name = preference ? @(preference) : @"system";
  NSAppearance* appearance = [name isEqualToString:@"light"]  ? [NSAppearance appearanceNamed:NSAppearanceNameAqua]
                             : [name isEqualToString:@"dark"] ? [NSAppearance appearanceNamed:NSAppearanceNameDarkAqua]
                                                              : nil;
  NSApp.appearance = appearance;
  for (NSWindow* window in NSApp.windows) {
    window.appearance = appearance;
  }
}

static NSString* const kAppearancePreferenceKey = @"browser.settings.appearancePreference";

/// Applies the stored appearance and keeps it while the setting changes, also from another process.
@interface OANativeAppearanceFollower : NSObject
@end

@implementation OANativeAppearanceFollower
- (void)observeValueForKeyPath:(NSString*)keyPath
                      ofObject:(id)object
                        change:(NSDictionary<NSKeyValueChangeKey, id>*)change
                       context:(void*)context {
  dispatch_async(dispatch_get_main_queue(), ^{
    NSString* preference = [NSUserDefaults.standardUserDefaults stringForKey:kAppearancePreferenceKey];
    oa_native_set_app_appearance(preference.UTF8String);
  });
}
@end

void oa_native_follow_appearance_preference(void) {
  static OANativeAppearanceFollower* follower;
  if (follower) {
    return;
  }
  follower = [OANativeAppearanceFollower new];
  NSString* preference = [NSUserDefaults.standardUserDefaults stringForKey:kAppearancePreferenceKey];
  oa_native_set_app_appearance(preference.UTF8String);
  [NSUserDefaults.standardUserDefaults addObserver:follower
                                        forKeyPath:kAppearancePreferenceKey
                                           options:NSKeyValueObservingOptionNew
                                           context:NULL];
}

/// Whether the system asks for less motion (Accessibility ▸ Display ▸ Reduce motion).
bool oa_native_reduce_motion(void) {
  return NSWorkspace.sharedWorkspace.accessibilityDisplayShouldReduceMotion;
}

/// An SF Symbol drawn in black at `scale` pixels a point, as PNG; `width` and `height` get its size in points.
/// NULL when the system has no such symbol. The caller frees the bytes with `oa_native_free`.
uint8_t* oa_native_symbol_png(const char* name, double point_size, double weight, double scale, double* width,
                              double* height, size_t* length) {
  @autoreleasepool {
    NSString* symbol = [NSString stringWithUTF8String:name];
    NSImageSymbolConfiguration* configuration =
        [NSImageSymbolConfiguration configurationWithPointSize:point_size weight:(NSFontWeight)weight];
    NSImage* image = [[NSImage imageWithSystemSymbolName:symbol accessibilityDescription:nil]
        imageWithSymbolConfiguration:configuration];
    if (!image) {
      return NULL;
    }
    const NSSize size = image.size;
    const NSInteger pixelsWide = (NSInteger)ceil(size.width * scale);
    const NSInteger pixelsHigh = (NSInteger)ceil(size.height * scale);
    NSBitmapImageRep* bitmap = [[NSBitmapImageRep alloc] initWithBitmapDataPlanes:NULL
                                                                       pixelsWide:pixelsWide
                                                                       pixelsHigh:pixelsHigh
                                                                    bitsPerSample:8
                                                                  samplesPerPixel:4
                                                                         hasAlpha:YES
                                                                         isPlanar:NO
                                                                   colorSpaceName:NSCalibratedRGBColorSpace
                                                                      bytesPerRow:0
                                                                     bitsPerPixel:0];
    bitmap.size = NSMakeSize(pixelsWide / scale, pixelsHigh / scale);
    [NSGraphicsContext saveGraphicsState];
    NSGraphicsContext.currentContext = [NSGraphicsContext graphicsContextWithBitmapImageRep:bitmap];
    // Only the symbol's coverage, in black, which GPUI colors. Monochrome, as a button's template symbol shows: every
    // layer in the one color (a hierarchical color dims the secondary layers, a crossed-out speaker's body), and the
    // layers that cut out of others stay cut out (a palette color fills the smiling face's eyes and mouth).
    // Applied to the configured image, the monochrome configuration alone would replace its size and weight: the
    // regular weight at the default size, stretched over the picture.
    NSImage* monochrome = [image
        imageWithSymbolConfiguration:[configuration configurationByApplyingConfiguration:
                                                        [NSImageSymbolConfiguration configurationPreferringMonochrome]]];
    const NSRect bounds = NSMakeRect(0, 0, size.width, size.height);
    [(monochrome ?: image) drawInRect:bounds fromRect:NSZeroRect operation:NSCompositingOperationSourceOver fraction:1];
    [NSColor.blackColor set];
    NSRectFillUsingOperation(bounds, NSCompositingOperationSourceAtop);
    [NSGraphicsContext restoreGraphicsState];
    NSData* png = [bitmap representationUsingType:NSBitmapImageFileTypePNG properties:@{}];
    if (!png.length) {
      return NULL;
    }
    uint8_t* bytes = malloc(png.length);
    memcpy(bytes, png.bytes, png.length);
    *width = size.width;
    *height = size.height;
    *length = png.length;
    return bytes;
  }
}

void oa_native_free(void* bytes) {
  free(bytes);
}

/// Hides the title bar a titled window draws over its content: a light top edge and a shade under it, which the
/// AppKit interface's borderless windows have neither of. The window keeps its title bar's dragging and resizing.
static void OpenArcHideTitlebar(NSWindow* window) {
  window.titlebarSeparatorStyle = NSTitlebarSeparatorStyleNone;
  // The title bar's container is a subview of the frame view, beside the content view; a window without a close
  // button (a pop-up's) has no button to find it from.
  for (NSView* view in window.contentView.superview.subviews) {
    if ([NSStringFromClass(view.class) containsString:@"TitlebarContainer"]) {
      view.hidden = YES;
    }
  }
}

/// A pop-up window GPUI made titled with a transparent title bar (`titlebar: None`) loses its title bar: in the
/// active app its top edge showed as a hairline across whatever lay under the window's clear top, as a tooltip's
/// window reaches 32 points above its bubble.
static void OpenArcHidePopupTitlebar(NSWindow* window) {
  // A closable child window (Settings) keeps its title bar: its close, minimize and zoom buttons live in it.
  if ((window.styleMask & NSWindowStyleMaskTitled) && !(window.styleMask & NSWindowStyleMaskClosable)
      && window.titlebarAppearsTransparent) {
    OpenArcHideTitlebar(window);
  }
}

/// Hides the system's close, minimize and zoom buttons of the window that holds `view`: the shell draws its own in
/// the sidebar, as the AppKit interface does.
void oa_native_hide_window_buttons(void* view) {
  NSWindow* window = ((__bridge NSView*)view).window;
  for (NSNumber* type in @[ @(NSWindowCloseButton), @(NSWindowMiniaturizeButton), @(NSWindowZoomButton) ]) {
    [window standardWindowButton:(NSWindowButton)type.integerValue].hidden = YES;
  }
  OpenArcHideTitlebar(window);
}

/// Lets the window holding `view` go into full screen. With its zoom button hidden AppKit no longer offers it by
/// itself, so the window's own Full Screen button, the shortcut and a page's fullscreen did nothing; the AppKit
/// interface's windows say so the same way.
void oa_native_allow_full_screen(void* view) {
  NSWindow* window = ((__bridge NSView*)view).window;
  window.collectionBehavior = (window.collectionBehavior & ~NSWindowCollectionBehaviorFullScreenNone) |
                              NSWindowCollectionBehaviorFullScreenPrimary;
}

/// Leaves the window holding `view` out of the Window menu's list, as AppKit leaves an installed site's borderless
/// window out, with the separator AppKit put above the list when it listed the window.
void oa_native_exclude_from_windows_menu(void* view) {
  NSWindow* window = ((__bridge NSView*)view).window;
  window.excludedFromWindowsMenu = YES;
  [NSApp removeWindowsItem:window];
  NSMenu* menu = NSApp.windowsMenu;
  if (menu.itemArray.lastObject.isSeparatorItem) {
    [menu removeItem:menu.itemArray.lastObject];
  }
}

static NSInteger OpenArcCenterItemIndex(NSMenu* menu) {
  for (NSMenuItem* item in menu.itemArray) {
    if ([NSStringFromSelector(item.action) isEqualToString:@"_zoomCenter:"]) {
      return [menu indexOfItem:item];
    }
  }
  return -1;
}

static void OpenArcPlaceFullScreenItem(void) {
  NSMenu* menu = NSApp.windowsMenu;
  NSMenuItem* full_screen = nil;
  for (NSMenuItem* item in menu.itemArray) {
    if (item.action == @selector(toggleFullScreen:) && !item.hidden) {
      full_screen = item;
    }
  }
  const NSInteger center = OpenArcCenterItemIndex(menu);
  if (!full_screen || center < 0 || [menu indexOfItem:full_screen] == center + 1) {
    return;
  }
  [menu removeItem:full_screen];
  [menu insertItem:full_screen atIndex:OpenArcCenterItemIndex(menu) + 1];
}

/// Keeps the Window menu's Enter Full Screen right after the system's Fill and Center, where AppKit puts it in a menu
/// bar whose View menu has none: the system adds those items to the menu after the app sets it, several in a row,
/// so the item moves once they are all in.
void oa_native_keep_full_screen_after_center(void) {
  static id observer;
  static BOOL pending;
  void (^place_soon)(void) = ^{
    if (pending) {
      return;
    }
    pending = YES;
    dispatch_async(dispatch_get_main_queue(), ^{
      pending = NO;
      OpenArcPlaceFullScreenItem();
    });
  };
  if (!observer) {
    observer = [NSNotificationCenter.defaultCenter addObserverForName:NSMenuDidAddItemNotification
                                                               object:nil
                                                                queue:nil
                                                           usingBlock:^(NSNotification* note) {
                                                             if (note.object == NSApp.windowsMenu) {
                                                               place_soon();
                                                             }
                                                           }];
  }
  place_soon();
}

/// The window's close button, as a click on the system's: the window may refuse.
void oa_native_perform_close(void* view) {
  [((__bridge NSView*)view).window performClose:nil];
}

/// Fetches `url` and waits for it, off the main thread: the body of a 2xx answer, or NULL. The caller frees it
/// with `oa_native_free`.
uint8_t* oa_native_fetch(const char* url, size_t* length) {
  @autoreleasepool {
    NSURL* address = [NSURL URLWithString:[NSString stringWithUTF8String:url]];
    if (!address) {
      return NULL;
    }
    __block NSData* body = nil;
    dispatch_semaphore_t done = dispatch_semaphore_create(0);
    NSURLSessionDataTask* task = [NSURLSession.sharedSession
          dataTaskWithURL:address
        completionHandler:^(NSData* data, NSURLResponse* response, NSError* error) {
          NSInteger status = [response isKindOfClass:NSHTTPURLResponse.class] ? ((NSHTTPURLResponse*)response).statusCode
                                                                              : 200;
          if (!error && status >= 200 && status < 300) {
            body = data;
          }
          dispatch_semaphore_signal(done);
        }];
    [task resume];
    dispatch_semaphore_wait(done, dispatch_time(DISPATCH_TIME_NOW, 15 * NSEC_PER_SEC));
    if (!body.length) {
      return NULL;
    }
    uint8_t* bytes = malloc(body.length);
    memcpy(bytes, body.bytes, body.length);
    *length = body.length;
    return bytes;
  }
}

/// Sends a request and waits for it, off the main thread: `method` to `url` with the `\n`-separated `Name: value`
/// lines of `headers` and `body_length` bytes of `body`. Writes the answer's status (0 when none came) and returns its
/// body, which the caller frees with `oa_native_free`; NULL when it has none.
uint8_t* oa_native_request(const char* method, const char* url, const char* headers, const uint8_t* body,
                           size_t body_length, int32_t* status, size_t* length) {
  @autoreleasepool {
    *status = 0;
    *length = 0;
    NSURL* address = [NSURL URLWithString:[NSString stringWithUTF8String:url]];
    if (!address) {
      return NULL;
    }
    static NSURLSession* session;
    static dispatch_once_t once;
    dispatch_once(&once, ^{
      NSURLSessionConfiguration* configuration = NSURLSessionConfiguration.ephemeralSessionConfiguration;
      configuration.HTTPCookieStorage = nil;
      configuration.HTTPShouldSetCookies = NO;
      configuration.URLCache = nil;
      configuration.timeoutIntervalForRequest = 20;
      configuration.timeoutIntervalForResource = 30;
      session = [NSURLSession sessionWithConfiguration:configuration];
    });
    NSMutableURLRequest* request = [NSMutableURLRequest requestWithURL:address];
    request.HTTPMethod = [NSString stringWithUTF8String:method];
    for (NSString* line in [[NSString stringWithUTF8String:headers] componentsSeparatedByString:@"\n"]) {
      NSRange colon = [line rangeOfString:@":"];
      if (colon.location == NSNotFound) {
        continue;
      }
      NSString* name = [line substringToIndex:colon.location];
      NSString* value = [[line substringFromIndex:colon.location + 1]
          stringByTrimmingCharactersInSet:NSCharacterSet.whitespaceCharacterSet];
      [request setValue:value forHTTPHeaderField:name];
    }
    if (body && body_length) {
      request.HTTPBody = [NSData dataWithBytes:body length:body_length];
    }
    __block NSData* answer = nil;
    __block NSInteger code = 0;
    dispatch_semaphore_t done = dispatch_semaphore_create(0);
    NSURLSessionDataTask* task = [session
        dataTaskWithRequest:request
          completionHandler:^(NSData* data, NSURLResponse* response, NSError* error) {
            if (!error && [response isKindOfClass:NSHTTPURLResponse.class]) {
              code = ((NSHTTPURLResponse*)response).statusCode;
              answer = data;
            }
            dispatch_semaphore_signal(done);
          }];
    [task resume];
    dispatch_semaphore_wait(done, dispatch_time(DISPATCH_TIME_NOW, 31 * NSEC_PER_SEC));
    *status = (int32_t)code;
    if (!answer.length) {
      return NULL;
    }
    uint8_t* bytes = malloc(answer.length);
    memcpy(bytes, answer.bytes, answer.length);
    *length = answer.length;
    return bytes;
  }
}

/// The session retains its policy until outstanding callbacks finish, including after a timeout.
@interface OpenArcPluginNetworkPolicy : NSObject <NSURLSessionTaskDelegate>
@property(nonatomic) void* context;
@property(nonatomic) bool (*allows)(void*, const char*);
@property(nonatomic) void (*releaseContext)(void*);
@property(atomic) BOOL refused;
- (BOOL)permitsURL:(NSURL*)url;
@end

@implementation OpenArcPluginNetworkPolicy
- (void)dealloc {
  if (_releaseContext) _releaseContext(_context);
}

- (BOOL)permitsURL:(NSURL*)url {
  return url && self.allows(self.context, url.absoluteString.UTF8String);
}

- (void)URLSession:(NSURLSession*)session
                       task:(NSURLSessionTask*)task
    willPerformHTTPRedirection:(NSHTTPURLResponse*)response
                    newRequest:(NSURLRequest*)request
             completionHandler:(void (^)(NSURLRequest*))completionHandler {
  if (self.refused || ![self permitsURL:request.URL]) {
    // Declining the redirect can return the original 3xx response. Never expose its body or headers.
    self.refused = YES;
    completionHandler(nil);
    return;
  }
  completionHandler(request);
}
@end

/// Sends an HTTP request as `oa_native_request` does, cookie-free and uncached, and also hands back the address the
/// answer came from after redirects (`final_url`) and its header lines (`name: value`, lowercase names, one a line),
/// both for the caller to free with `oa_native_free`. NULL with a zero status when no answer came.
uint8_t* oa_native_request_detailed(const char* method, const char* url, const char* headers, const uint8_t* body,
                                    size_t body_length, int32_t* status, char** final_url, char** response_headers,
                                    size_t* length, void* context, bool (*allows)(void*, const char*),
                                    void (*release_context)(void*), bool* refused) {
  @autoreleasepool {
    OpenArcPluginNetworkPolicy* policy = [[OpenArcPluginNetworkPolicy alloc] init];
    policy.context = context;
    policy.allows = allows;
    policy.releaseContext = release_context;
    *refused = false;
    *status = 0;
    *length = 0;
    *final_url = NULL;
    *response_headers = NULL;
    NSURL* address = [NSURL URLWithString:[NSString stringWithUTF8String:url]];
    if (![policy permitsURL:address]) {
      *refused = true;
      return NULL;
    }
    NSURLSessionConfiguration* configuration = NSURLSessionConfiguration.ephemeralSessionConfiguration;
    configuration.HTTPCookieStorage = nil;
    configuration.HTTPShouldSetCookies = NO;
    configuration.URLCache = nil;
    configuration.timeoutIntervalForRequest = 30;
    configuration.timeoutIntervalForResource = 30;
    NSURLSession* session = [NSURLSession sessionWithConfiguration:configuration delegate:policy delegateQueue:nil];
    NSMutableURLRequest* request = [NSMutableURLRequest requestWithURL:address];
    request.HTTPMethod = [NSString stringWithUTF8String:method];
    for (NSString* line in [[NSString stringWithUTF8String:headers] componentsSeparatedByString:@"\n"]) {
      NSRange colon = [line rangeOfString:@":"];
      if (colon.location == NSNotFound) {
        continue;
      }
      NSString* value = [[line substringFromIndex:colon.location + 1]
          stringByTrimmingCharactersInSet:NSCharacterSet.whitespaceCharacterSet];
      [request setValue:value forHTTPHeaderField:[line substringToIndex:colon.location]];
    }
    if (body && body_length) {
      request.HTTPBody = [NSData dataWithBytes:body length:body_length];
    }
    __block NSData* answer = nil;
    __block NSHTTPURLResponse* reply = nil;
    dispatch_semaphore_t done = dispatch_semaphore_create(0);
    NSURLSessionDataTask* task = [session dataTaskWithRequest:request
                                            completionHandler:^(NSData* data, NSURLResponse* response, NSError* error) {
                                              if (!error && [response isKindOfClass:NSHTTPURLResponse.class]) {
                                                reply = (NSHTTPURLResponse*)response;
                                                answer = data;
                                              }
                                              dispatch_semaphore_signal(done);
                                            }];
    [task resume];
    if (dispatch_semaphore_wait(done, dispatch_time(DISPATCH_TIME_NOW, 31 * NSEC_PER_SEC)) != 0) {
      [session invalidateAndCancel];
      return NULL;
    }
    [session finishTasksAndInvalidate];
    if (policy.refused || (reply && ![policy permitsURL:reply.URL])) {
      *refused = true;
      return NULL;
    }
    if (!reply) {
      return NULL;
    }
    *status = (int32_t)reply.statusCode;
    *final_url = strdup(reply.URL.absoluteString.UTF8String ?: "");
    NSMutableArray<NSString*>* lines = [NSMutableArray array];
    [reply.allHeaderFields enumerateKeysAndObjectsUsingBlock:^(id name, id value, BOOL* __unused stop) {
      [lines addObject:[NSString stringWithFormat:@"%@: %@", [[name description] lowercaseString], value]];
    }];
    *response_headers = strdup([lines componentsJoinedByString:@"\n"].UTF8String ?: "");
    uint8_t* bytes = malloc(MAX(answer.length, 1));
    memcpy(bytes, answer.bytes, answer.length);
    *length = answer.length;
    return bytes;
  }
}

/// The panel that asks the person to turn a plugin on: its title asks, the body lists what the plugin may do, and Leave
/// Off (Escape) or an explicit click on Turn On answers. A non-activating panel over `view`'s window, as the AppKit interface's
/// `BrowserPluginConsentPanel`; `done` runs once with the answer.
@interface OpenArcPluginConsentPanel : NSPanel
@property(nonatomic, copy) void (^answer)(BOOL);
@end

@implementation OpenArcPluginConsentPanel

- (BOOL)canBecomeMainWindow {
  return NO;
}

- (void)finish:(BOOL)approved {
  void (^answer)(BOOL) = self.answer;
  self.answer = nil;
  [self.parentWindow removeChildWindow:self];
  [self orderOut:nil];
  if (answer) {
    answer(approved);
  }
}

- (void)allow:(id)sender {
  [self finish:YES];
}

- (void)leave:(id)sender {
  [self finish:NO];
}

@end

void oa_native_plugin_consent(void* view, const char* title, const char* body, const char* allow, const char* leave,
                              void (*done)(void* context, bool approved), void* context) {
  NSWindow* parent = view ? ((__bridge NSView*)view).window : nil;
  OpenArcPluginConsentPanel* panel =
      [[OpenArcPluginConsentPanel alloc] initWithContentRect:NSMakeRect(0, 0, 380, 10)
                                                   styleMask:NSWindowStyleMaskTitled | NSWindowStyleMaskNonactivatingPanel
                                                     backing:NSBackingStoreBuffered
                                                       defer:YES];
  panel.title = [NSString stringWithUTF8String:title];
  panel.releasedWhenClosed = NO;
  panel.becomesKeyOnlyIfNeeded = YES;
  panel.hidesOnDeactivate = NO;
  panel.accessibilityIdentifier = @"browser.plugin.consent";
  NSTextField* text = [NSTextField wrappingLabelWithString:[NSString stringWithUTF8String:body]];
  text.font = [NSFont systemFontOfSize:12];
  text.preferredMaxLayoutWidth = 320;
  [text.widthAnchor constraintEqualToConstant:320].active = YES;
  NSButton* leaveButton = [NSButton buttonWithTitle:[NSString stringWithUTF8String:leave]
                                             target:panel
                                             action:@selector(leave:)];
  NSButton* allowButton = [NSButton buttonWithTitle:[NSString stringWithUTF8String:allow]
                                             target:panel
                                             action:@selector(allow:)];
  leaveButton.bezelStyle = NSBezelStyleRounded;
  allowButton.bezelStyle = NSBezelStyleRounded;
  leaveButton.keyEquivalent = @"\033";
  NSStackView* buttons = [NSStackView stackViewWithViews:@[ leaveButton, allowButton ]];
  buttons.orientation = NSUserInterfaceLayoutOrientationHorizontal;
  buttons.spacing = 8;
  NSStackView* stack = [NSStackView stackViewWithViews:@[ text, buttons ]];
  stack.orientation = NSUserInterfaceLayoutOrientationVertical;
  stack.spacing = 14;
  stack.alignment = NSLayoutAttributeLeading;
  stack.edgeInsets = NSEdgeInsetsMake(16, 20, 16, 20);
  panel.contentView = stack;
  [panel setContentSize:stack.fittingSize];
  // Kept until answered.
  static NSMutableSet<OpenArcPluginConsentPanel*>* open;
  if (!open) {
    open = [NSMutableSet set];
  }
  [open addObject:panel];
  __weak OpenArcPluginConsentPanel* weakPanel = panel;
  panel.answer = ^(BOOL approved) {
    done(context, approved);
    OpenArcPluginConsentPanel* shown = weakPanel;
    if (shown) {
      dispatch_async(dispatch_get_main_queue(), ^{
        [open removeObject:shown];
      });
    }
  };
  if (parent) {
    NSRect frame = parent.frame;
    [panel setFrameOrigin:NSMakePoint(NSMidX(frame) - NSWidth(panel.frame) / 2,
                                      NSMidY(frame) - NSHeight(panel.frame) / 2)];
    [parent addChildWindow:panel ordered:NSWindowAbove];
  } else {
    [panel center];
    [panel orderFront:nil];
  }
}

/// Fetches a page with a browser's user agent and `Accept`, waiting for it: the body when the answer succeeds, its type
/// contains `mime` and it is at most `limit` bytes, else NULL. The caller frees it with `oa_native_free`.
uint8_t* oa_native_fetch_page(const char* url, const char* user_agent, const char* accept, const char* mime,
                              size_t limit, size_t* length) {
  @autoreleasepool {
    NSURL* address = [NSURL URLWithString:[NSString stringWithUTF8String:url]];
    if (!address) {
      return NULL;
    }
    static NSURLSession* session;
    static dispatch_once_t once;
    dispatch_once(&once, ^{
      NSURLSessionConfiguration* configuration = NSURLSessionConfiguration.ephemeralSessionConfiguration;
      configuration.HTTPCookieStorage = nil;
      configuration.HTTPShouldSetCookies = NO;
      configuration.URLCache = nil;
      configuration.timeoutIntervalForRequest = 10;
      configuration.timeoutIntervalForResource = 15;
      session = [NSURLSession sessionWithConfiguration:configuration];
    });
    NSMutableURLRequest* request = [NSMutableURLRequest requestWithURL:address
                                                           cachePolicy:NSURLRequestUseProtocolCachePolicy
                                                       timeoutInterval:10];
    [request setValue:[NSString stringWithUTF8String:user_agent] forHTTPHeaderField:@"User-Agent"];
    [request setValue:[NSString stringWithUTF8String:accept] forHTTPHeaderField:@"Accept"];
    NSString* wanted = [NSString stringWithUTF8String:mime];
    __block NSData* body = nil;
    dispatch_semaphore_t done = dispatch_semaphore_create(0);
    NSURLSessionDataTask* task = [session
        dataTaskWithRequest:request
          completionHandler:^(NSData* data, NSURLResponse* response, NSError* error) {
            NSInteger status =
                [response isKindOfClass:NSHTTPURLResponse.class] ? ((NSHTTPURLResponse*)response).statusCode : 200;
            NSString* type = response.MIMEType ?: wanted;
            if (!error && status >= 200 && status < 300 && data.length <= limit &&
                (!wanted.length || [type containsString:wanted])) {
              body = data;
            }
            dispatch_semaphore_signal(done);
          }];
    [task resume];
    dispatch_semaphore_wait(done, dispatch_time(DISPATCH_TIME_NOW, 16 * NSEC_PER_SEC));
    if (!body.length) {
      return NULL;
    }
    uint8_t* bytes = malloc(body.length);
    memcpy(bytes, body.bytes, body.length);
    *length = body.length;
    return bytes;
  }
}

/// A menu item for `oa_native_popup_menu`: `depth` nests it under the last item one level up; a NULL title is a
/// separator. `key` and `modifiers` (1 command, 2 shift, 4 option, 8 control) show its shortcut, `symbol` names an SF
/// Symbol for its image, `share_url` makes it a submenu of the sharing services for that address, `header` makes it
/// a section header, and `share_file` with `share_service` makes it that sharing service for the file at that path,
/// with the service's image. `alternate` shows it in place of the item before it while Option is held. `image` is a
/// picture's file (PNG) shown at 16 pt.
typedef struct oa_native_menu_item {
  const char* title;
  int32_t depth;
  bool enabled;
  bool checked;
  const char* key;
  uint32_t modifiers;
  const char* symbol;
  const char* share_url;
  const char* share_subject;
  bool header;
  const char* share_file;
  const char* share_service;
  bool alternate;
  const uint8_t* image;
  size_t image_length;
} oa_native_menu_item;

@interface OpenArcShellMenuTarget : NSObject
@property(nonatomic) NSInteger chosen;
@end

@implementation OpenArcShellMenuTarget
- (void)choose:(NSMenuItem*)item {
  self.chosen = item.tag;
}

- (void)share:(NSMenuItem*)item {
  // Each pane has its own Share submenu, all with this same target.
  NSArray* choice = item.representedObject;
  NSSharingService* service = choice[0];
  service.subject = choice[2];
  [service performWithItems:choice[1]];
}

- (void)shareFile:(NSMenuItem*)item {
  NSArray* pair = item.representedObject;
  [(NSSharingService*)pair.firstObject performWithItems:@[ pair.lastObject ]];
}
@end

/// The sharing services for `items`, as the AppKit interface lists them: the system's, without the reading list.
static NSArray<NSSharingService*>* oa_sharing_services(NSArray* items) {
  SEL selector = NSSelectorFromString(@"sharingServicesForItems:");
  if (![NSSharingService respondsToSelector:selector]) {
    return @[];
  }
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Warc-performSelector-leaks"
  NSArray<NSSharingService*>* services = [NSSharingService performSelector:selector withObject:items];
#pragma clang diagnostic pop
  NSString* readingList = [NSSharingService sharingServiceNamed:NSSharingServiceNameAddToSafariReadingList].menuItemTitle;
  NSMutableArray* kept = [NSMutableArray array];
  for (NSSharingService* service in services) {
    if (!readingList || ![service.menuItemTitle isEqualToString:readingList]) {
      [kept addObject:service];
    }
  }
  return kept;
}

// A single monitor dispatches to the addressed window. The window owns its Rust callback,
// including the sender that keeps its Escape task alive.
static char OpenArcEscapeKey;

@interface OpenArcPageEscape : NSObject {
 @public
  bool (*callback)(void*, bool);
  void* context;
  void (*destroy)(void*);
  bool popup;
  __weak NSResponder* previous;
}
@end

@implementation OpenArcPageEscape
- (void)windowClosed:(NSNotification*)notification {
  objc_setAssociatedObject(notification.object, &OpenArcEscapeKey, nil, OBJC_ASSOCIATION_RETAIN_NONATOMIC);
}

- (void)dealloc {
  destroy(context);
}
@end

void oa_native_watch_page_escape(void* view, bool popup, bool (*callback)(void*, bool), void* context,
                                 void (*destroy)(void*)) {
  NSWindow* window = ((__bridge NSView*)view).window;
  if (!window) {
    destroy(context);
    return;
  }
  OpenArcPageEscape* watch = [OpenArcPageEscape new];
  watch->popup = popup;
  watch->callback = callback;
  watch->context = context;
  watch->destroy = destroy;
  objc_setAssociatedObject(window, &OpenArcEscapeKey, watch, OBJC_ASSOCIATION_RETAIN_NONATOMIC);
  [NSNotificationCenter.defaultCenter addObserver:watch selector:@selector(windowClosed:)
                                            name:NSWindowWillCloseNotification object:window];

  static dispatch_once_t once;
  dispatch_once(&once, ^{
    Class gpuiView = NSClassFromString(@"GPUIView");
    const NSEventModifierFlags modifiers =
        NSEventModifierFlagCommand | NSEventModifierFlagShift | NSEventModifierFlagOption | NSEventModifierFlagControl;
    [NSEvent addLocalMonitorForEventsMatchingMask:NSEventMaskKeyDown handler:^NSEvent*(NSEvent* event) {
      if (event.keyCode != 53 || event.isARepeat || (event.modifierFlags & modifiers) != 0) {
        return event;
      }
      NSWindow* target = event.window;
      // The callback can close its own window.
      __attribute__((objc_precise_lifetime)) OpenArcPageEscape* owner =
          objc_getAssociatedObject(target, &OpenArcEscapeKey);
      if (!owner) {
        return event;
      }
      // An extension popup owns plain Escape even while focus is on its GPUI host.
      // A page in a browser window must still leave native text and shell controls alone.
      if (owner->popup) {
        return owner->callback(owner->context, false) ? nil : event;
      }
      NSResponder* responder = target.firstResponder;
      if (![responder isKindOfClass:NSView.class] || [responder isKindOfClass:NSText.class] ||
          (gpuiView && [responder isKindOfClass:gpuiView])) {
        owner->previous = nil;
        return event;
      }
      bool samePage = owner->previous == responder;
      owner->previous = responder;
      return owner->callback(owner->context, samePage) ? nil : event;
    }];
  });
}

/// The picture of an icon name that holds an emoji (`emoji:` and the emoji), nil for a symbol's.
static NSImage* OAEmojiImage(NSString* name) {
  NSString* prefix = @"emoji:";
  if (![name hasPrefix:prefix]) return nil;
  NSAttributedString* text =
      [[NSAttributedString alloc] initWithString:[name substringFromIndex:prefix.length]
                                      attributes:@{NSFontAttributeName : [NSFont systemFontOfSize:13]}];
  const NSSize size = text.size;
  return [NSImage imageWithSize:NSMakeSize(16, 16)
                        flipped:NO
                 drawingHandler:^BOOL(NSRect bounds) {
                   [text drawAtPoint:NSMakePoint((NSWidth(bounds) - size.width) / 2, (NSHeight(bounds) - size.height) / 2)];
                   return YES;
                 }];
}

/// Shows a context menu at `x`, `y` (points from the top left of `view`) and waits for it: the index of the item
/// chosen, or -1. A sharing service chosen shares there and then.
int32_t oa_native_popup_menu(void* view, double x, double y, const oa_native_menu_item* items, int32_t count,
                             int32_t selected) {
  @autoreleasepool {
    NSView* host = (__bridge NSView*)view;
    OpenArcShellMenuTarget* target = [[OpenArcShellMenuTarget alloc] init];
    target.chosen = -1;
    NSMenu* root = [[NSMenu alloc] init];
    root.autoenablesItems = NO;
    NSMutableArray<NSMenu*>* levels = [NSMutableArray arrayWithObject:root];
    NSMenuItem* last = nil;
    for (int32_t index = 0; index < count; index++) {
      const oa_native_menu_item item = items[index];
      while ((int32_t)levels.count > item.depth + 1) {
        [levels removeLastObject];
      }
      if ((int32_t)levels.count < item.depth + 1 && last) {
        NSMenu* submenu = [[NSMenu alloc] initWithTitle:last.title];
        submenu.autoenablesItems = NO;
        last.submenu = submenu;
        last.action = nil;
        [levels addObject:submenu];
      }
      NSMenu* menu = levels.lastObject;
      if (!item.title) {
        [menu addItem:NSMenuItem.separatorItem];
        last = nil;
        continue;
      }
      if (item.header) {
        NSString* title = [NSString stringWithUTF8String:item.title];
        if (@available(macOS 14.0, *)) {
          [menu addItem:[NSMenuItem sectionHeaderWithTitle:title]];
        } else {
          // Before macOS 14 a section's title is a disabled item.
          NSMenuItem* header = [[NSMenuItem alloc] initWithTitle:title action:nil keyEquivalent:@""];
          header.enabled = NO;
          [menu addItem:header];
        }
        last = nil;
        continue;
      }
      NSString* key = item.key ? [NSString stringWithUTF8String:item.key] : @"";
      NSMenuItem* entry = [[NSMenuItem alloc] initWithTitle:[NSString stringWithUTF8String:item.title]
                                                     action:@selector(choose:)
                                              keyEquivalent:key];
      NSEventModifierFlags flags = 0;
      if (item.modifiers & 1) flags |= NSEventModifierFlagCommand;
      if (item.modifiers & 2) flags |= NSEventModifierFlagShift;
      if (item.modifiers & 4) flags |= NSEventModifierFlagOption;
      if (item.modifiers & 8) flags |= NSEventModifierFlagControl;
      if (item.alternate) {
        flags |= NSEventModifierFlagOption;
        entry.alternate = YES;
      }
      entry.keyEquivalentModifierMask = flags;
      entry.target = target;
      entry.tag = index;
      entry.enabled = item.enabled;
      entry.state = item.checked ? NSControlStateValueOn : NSControlStateValueOff;
      if (item.symbol) {
        NSString* name = [NSString stringWithUTF8String:item.symbol];
        entry.image = OAEmojiImage(name) ?: [NSImage imageWithSystemSymbolName:name accessibilityDescription:nil]
                                         ?: [NSImage imageNamed:name];
      }
      if (item.image) {
        NSImage* image = [[NSImage alloc] initWithData:[NSData dataWithBytes:item.image length:item.image_length]];
        image.size = NSMakeSize(16, 16);
        entry.image = image;
      }
      if (item.share_url) {
        NSString* address = [NSString stringWithUTF8String:item.share_url];
        NSURL* url = [NSURL URLWithString:address];
        NSArray* shareItems = url ? @[ url ] : @[ address ];
        NSString* shareSubject = item.share_subject ? [NSString stringWithUTF8String:item.share_subject] : @"";
        NSMenu* submenu = [[NSMenu alloc] initWithTitle:entry.title];
        submenu.autoenablesItems = NO;
        for (NSSharingService* service in oa_sharing_services(shareItems)) {
          NSMenuItem* shared = [[NSMenuItem alloc] initWithTitle:service.menuItemTitle
                                                          action:@selector(share:)
                                                   keyEquivalent:@""];
          shared.target = target;
          shared.image = service.image;
          shared.representedObject = @[ service, shareItems, shareSubject ];
          [submenu addItem:shared];
        }
        entry.submenu = submenu;
        entry.action = nil;
      }
      if (item.share_file && item.share_service) {
        NSSharingService* service =
            [NSSharingService sharingServiceNamed:[NSString stringWithUTF8String:item.share_service]];
        if (service) {
          entry.image = service.image;
          entry.representedObject = @[ service, [NSURL fileURLWithPath:[NSString stringWithUTF8String:item.share_file]] ];
          entry.action = @selector(shareFile:);
        }
      }
      [menu addItem:entry];
      last = entry;
    }
    NSMenuItem* aligned = nil;
    if (selected >= 0 && selected < root.numberOfItems) {
      aligned = [root itemAtIndex:selected];
      // The anchor is the title's leading center. NSMenu positions the item's top corner, including the check.
      x -= 24;
      y -= 12;
    }
    const NSPoint point = host.isFlipped ? NSMakePoint(x, y) : NSMakePoint(x, host.bounds.size.height - y);
    [root popUpMenuPositioningItem:aligned atLocation:point inView:host];
    return (int32_t)target.chosen;
  }
}

/// Shows the window of a view, never taking the pointer and never key, as a tooltip's panel shows.
void oa_native_ignore_mouse(void* view) {
  NSView* host = (__bridge NSView*)view;
  host.window.ignoresMouseEvents = YES;
  // The panel draws its bubble's own shadows; the system's would outline the whole transparent window.
  host.window.hasShadow = NO;
  OpenArcHidePopupTitlebar(host.window);
  [host.window orderFront:nil];
}

/// The Space creation page's picture, 80 × 52 pt at `scale`: three white cards fanned out with an emoji each, as the
/// AppKit interface's `BrowserSpaceCreationHero` draws them. PNG bytes the caller frees with `oa_native_free`.
uint8_t* oa_native_space_creation_hero_png(double scale, size_t* length) {
  @autoreleasepool {
    const NSInteger pixelsWide = (NSInteger)ceil(80 * scale);
    const NSInteger pixelsHigh = (NSInteger)ceil(52 * scale);
    NSBitmapImageRep* bitmap = [[NSBitmapImageRep alloc] initWithBitmapDataPlanes:NULL
                                                                       pixelsWide:pixelsWide
                                                                       pixelsHigh:pixelsHigh
                                                                    bitsPerSample:8
                                                                  samplesPerPixel:4
                                                                         hasAlpha:YES
                                                                         isPlanar:NO
                                                                   colorSpaceName:NSCalibratedRGBColorSpace
                                                                      bytesPerRow:0
                                                                     bitsPerPixel:0];
    bitmap.size = NSMakeSize(80, 52);
    [NSGraphicsContext saveGraphicsState];
    NSGraphicsContext* base = [NSGraphicsContext graphicsContextWithBitmapImageRep:bitmap];
    CGContextRef cg = base.CGContext;
    // The page draws top down, as a flipped view.
    CGContextTranslateCTM(cg, 0, 52);
    CGContextScaleCTM(cg, 1, -1);
    NSGraphicsContext.currentContext = [NSGraphicsContext graphicsContextWithCGContext:cg flipped:YES];
    struct Card {
      NSString* emoji;
      CGFloat angle, x, y;
    } cards[] = {{@"🌴", -14, 2, 8}, {@"📚", 14, 44, 8}, {@"💻", 0, 21, 3}};
    for (int index = 0; index < 3; index++) {
      CGContextSaveGState(cg);
      CGContextTranslateCTM(cg, cards[index].x + 17, cards[index].y + 21);
      CGContextRotateCTM(cg, cards[index].angle * M_PI / 180);
      NSRect rect = NSMakeRect(-17, -21, 34, 42);
      [NSColor.whiteColor setFill];
      [[NSBezierPath bezierPathWithRoundedRect:rect xRadius:3 yRadius:3] fill];
      NSDictionary* attributes = @{NSFontAttributeName : [NSFont systemFontOfSize:22]};
      NSSize size = [cards[index].emoji sizeWithAttributes:attributes];
      [cards[index].emoji drawAtPoint:NSMakePoint(-size.width / 2, -size.height / 2) withAttributes:attributes];
      CGContextRestoreGState(cg);
    }
    [NSGraphicsContext restoreGraphicsState];
    NSData* png = [bitmap representationUsingType:NSBitmapImageFileTypePNG properties:@{}];
    if (!png.length) {
      return NULL;
    }
    uint8_t* bytes = malloc(png.length);
    memcpy(bytes, png.bytes, png.length);
    *length = png.length;
    return bytes;
  }
}

/// Copy File: the file on the general pasteboard, and for a picture its image too, so both Finder and editors can
/// paste it, as the AppKit interface's `BrowserDownloadFileMenu.copy` does.
void oa_native_copy_file(const char* path) {
  @autoreleasepool {
    NSURL* url = [NSURL fileURLWithPath:[NSString stringWithUTF8String:path]];
    NSMutableArray<id<NSPasteboardWriting>>* objects = [NSMutableArray arrayWithObject:url];
    NSImage* image = [[NSImage alloc] initWithContentsOfURL:url];
    if (image) {
      [objects addObject:image];
    }
    [NSPasteboard.generalPasteboard clearContents];
    [NSPasteboard.generalPasteboard writeObjects:objects];
  }
}

/// The ways to send the file at `path` straight from the downloads tray, as the AppKit interface's
/// `BrowserDownloadFileMenu` lists them: Messages and AirDrop, those that can take it, a line each, the service's name
/// and its menu title apart by a tab. The caller frees it with `oa_native_free`.
char* oa_native_file_share_services(const char* path) {
  @autoreleasepool {
    NSURL* url = [NSURL fileURLWithPath:[NSString stringWithUTF8String:path]];
    NSMutableArray<NSString*>* lines = [NSMutableArray array];
    for (NSSharingServiceName name in @[ NSSharingServiceNameComposeMessage, NSSharingServiceNameSendViaAirDrop ]) {
      NSSharingService* service = [NSSharingService sharingServiceNamed:name];
      if (service && [service canPerformWithItems:@[ url ]]) {
        [lines addObject:[NSString stringWithFormat:@"%@\t%@", name, service.menuItemTitle]];
      }
    }
    return strdup([lines componentsJoinedByString:@"\n"].UTF8String);
  }
}

/// The name of the app that opens the file at `path` by default, as Finder shows it without its extension, or NULL
/// when none claims it. The caller frees it with `oa_native_free`.
char* oa_native_default_app_name(const char* path) {
  @autoreleasepool {
    NSURL* url = [NSURL fileURLWithPath:[NSString stringWithUTF8String:path]];
    NSURL* application = [NSWorkspace.sharedWorkspace URLForApplicationToOpenURL:url];
    if (!application) {
      return NULL;
    }
    NSString* name = [NSFileManager.defaultManager displayNameAtPath:application.path].stringByDeletingPathExtension;
    return name.length ? strdup(name.UTF8String) : NULL;
  }
}

/// Move to Trash, as Finder does; `done` runs on the main thread with whether it went.
void oa_native_move_to_trash(const char* path) {
  @autoreleasepool {
    NSURL* url = [NSURL fileURLWithPath:[NSString stringWithUTF8String:path]];
    [NSWorkspace.sharedWorkspace recycleURLs:@[ url ] completionHandler:nil];
  }
}

/// Plays a sound file; the sound keeps itself while it plays.
void oa_native_play_sound(const char* path) {
  @autoreleasepool {
    [[[NSSound alloc] initWithContentsOfFile:[NSString stringWithUTF8String:path] byReference:YES] play];
  }
}

/// Seconds since the last key, click, scroll or pointer move in the login session.
double oa_native_seconds_since_input(void) {
  return CGEventSourceSecondsSinceLastEventType(kCGEventSourceStateCombinedSessionState, kCGAnyInputEventType);
}

/// Whether a key went down in the last second or a mouse button is held in the login session.
bool oa_native_person_is_typing(void) {
  CGEventSourceStateID session = kCGEventSourceStateCombinedSessionState;
  return CGEventSourceSecondsSinceLastEventType(session, kCGEventKeyDown) < 1 ||
         CGEventSourceButtonState(session, kCGMouseButtonLeft);
}

/// The data stored in the app's defaults under `key`, or NULL. The caller frees it with `oa_native_free`.
uint8_t* oa_native_defaults_data(const char* key, size_t* length) {
  @autoreleasepool {
    NSData* data = [NSUserDefaults.standardUserDefaults dataForKey:[NSString stringWithUTF8String:key]];
    if (!data) {
      return NULL;
    }
    uint8_t* bytes = malloc(MAX(data.length, 1));
    memcpy(bytes, data.bytes, data.length);
    *length = data.length;
    return bytes;
  }
}

/// Stores `length` bytes in the app's defaults under `key`; NULL removes the key.
void oa_native_set_defaults_data(const char* key, const uint8_t* bytes, size_t length) {
  @autoreleasepool {
    NSString* name = [NSString stringWithUTF8String:key];
    if (bytes) {
      [NSUserDefaults.standardUserDefaults setObject:[NSData dataWithBytes:bytes length:length] forKey:name];
    } else {
      [NSUserDefaults.standardUserDefaults removeObjectForKey:name];
    }
  }
}

/// What `self` answers `_cmd` with above the classes it was given `ours` for: the class's own answer before that.
static IMP OpenArcInheritedImplementation(id self, SEL _cmd, IMP ours) {
  Class owner = object_getClass(self);
  while (class_getSuperclass(owner) && class_getMethodImplementation(class_getSuperclass(owner), _cmd) == ours) {
    owner = class_getSuperclass(owner);
  }
  Class superclass = class_getSuperclass(owner);
  return superclass ? class_getMethodImplementation(superclass, _cmd) : NULL;
}

/// Makes the class of `window` answer `selector` with `implementation`, which falls back to what the class answered
/// for a window it was not asked for; whether the class answers it at all.
static BOOL OpenArcOverrideWindowMethod(NSWindow* window, SEL selector, IMP implementation) {
  Method inherited = class_getInstanceMethod(object_getClass(window), selector);
  if (!inherited) {
    return NO;
  }
  if (method_getImplementation(inherited) != implementation) {
    class_addMethod(object_getClass(window), selector, implementation, method_getTypeEncoding(inherited));
  }
  return YES;
}

static const void* OpenArcAlwaysActiveKey = &OpenArcAlwaysActiveKey;

/// A popover window's `_hasActiveAppearance`: always active, so its glass keeps one look whether or not it, the window
/// it points from or the app has the keys, as the shell's other materials keep `NSVisualEffectStateActive`.
static BOOL OpenArcPopoverWindowHasActiveAppearance(NSWindow* self, SEL _cmd) {
  if (objc_getAssociatedObject(self, OpenArcAlwaysActiveKey)) {
    return YES;
  }
  IMP inherited = OpenArcInheritedImplementation(self, _cmd, (IMP)OpenArcPopoverWindowHasActiveAppearance);
  return inherited ? ((BOOL (*)(id, SEL))inherited)(self, _cmd) : NO;
}

/// A popover's window: borderless, so the system draws no title bar edge or corner mask of its own over the card
/// the shell draws, and with the system's shadow around the card's shape, as an `NSPopover`'s. Its glass always
/// shows its active look, while the keys stay with the window it points from unless a popover's field takes them.
void oa_native_make_popover_window(void* view) {
  NSWindow* window = ((__bridge NSView*)view).window;
  window.styleMask = NSWindowStyleMaskBorderless | (window.styleMask & NSWindowStyleMaskNonactivatingPanel);
  window.opaque = NO;
  window.backgroundColor = NSColor.clearColor;
  window.hasShadow = YES;
  [window invalidateShadow];
  if (OpenArcOverrideWindowMethod(window, NSSelectorFromString(@"_hasActiveAppearance"),
                                  (IMP)OpenArcPopoverWindowHasActiveAppearance)) {
    objc_setAssociatedObject(window, OpenArcAlwaysActiveKey, @YES, OBJC_ASSOCIATION_RETAIN_NONATOMIC);
  }
}

/// A titled panel the shell opened (`WindowKind::Floating`) as a utility panel: the small title bar, the normal
/// window level with its browser window, keys only for a field, and the app left in the background.
void oa_native_make_utility_panel(void* view) {
  NSWindow* window = ((__bridge NSView*)view).window;
  if (![window isKindOfClass:NSPanel.class]) {
    return;
  }
  NSPanel* panel = (NSPanel*)window;
  panel.styleMask |= NSWindowStyleMaskUtilityWindow | NSWindowStyleMaskNonactivatingPanel;
  panel.floatingPanel = NO;
  panel.level = NSNormalWindowLevel;
  panel.becomesKeyOnlyIfNeeded = YES;
  panel.hidesOnDeactivate = NO;
}

/// The continuous corner `NSPopover` draws on macOS 26 (20 points), as offsets along its two edges.
static const CGFloat OpenArcPopoverCorner[7] = {30.5733, 21.7698, 17.3681, 12.6299, 1.4982, 7.4565, 3.3812};

/// One corner at `x`, `y` whose edges run along `sx` and `sy`, scaled by `scale`: from the vertical edge to the
/// horizontal one, or back.
static void OpenArcAddPopoverCorner(CGMutablePathRef path, CGFloat x, CGFloat y, CGFloat sx, CGFloat sy,
                                    CGFloat scale, BOOL fromVertical) {
  CGPoint p[10];
  const CGFloat* k = OpenArcPopoverCorner;
  // The corner's points from the vertical edge to the horizontal one.
  const CGFloat offsets[10][2] = {{0, k[0]},    {0, k[1]},    {0, k[2]}, {k[4], k[3]}, {k[6], k[5]},
                                  {k[5], k[6]}, {k[3], k[4]}, {k[2], 0}, {k[1], 0},    {k[0], 0}};
  for (int i = 0; i < 10; i++) {
    const int at = fromVertical ? i : 9 - i;
    p[i] = CGPointMake(x + sx * offsets[at][0] * scale, y + sy * offsets[at][1] * scale);
  }
  if (CGPathIsEmpty(path)) {
    CGPathMoveToPoint(path, NULL, p[0].x, p[0].y);
  } else {
    CGPathAddLineToPoint(path, NULL, p[0].x, p[0].y);
  }
  for (int i = 1; i < 10; i += 3) {
    CGPathAddCurveToPoint(path, NULL, p[i].x, p[i].y, p[i + 1].x, p[i + 1].y, p[i + 2].x, p[i + 2].y);
  }
}

/// The outline of a popover: a card with `NSPopover`'s corners filling `bounds` (y up) below an arrow `arrow` points
/// tall whose tip is `tip` points from the leading edge, as `NSPopover` draws it on macOS 26; a negative `tip` leaves
/// the arrow out and the card fills `bounds`.
static CGPathRef OpenArcPopoverPath(NSRect bounds, CGFloat tip, CGFloat arrow) {
  CGMutablePathRef path = CGPathCreateMutable();
  const CGFloat left = NSMinX(bounds), right = NSMaxX(bounds), bottom = NSMinY(bounds);
  const CGFloat top = NSMaxY(bounds) - (tip >= 0 ? arrow : 0);
  // A card too small for the corners takes smaller ones.
  const CGFloat scale = MIN(1, MIN(NSWidth(bounds), top - bottom) / (2 * OpenArcPopoverCorner[0]));
  OpenArcAddPopoverCorner(path, left, top, 1, -1, scale, YES);
  if (tip >= 0) {
    // The arrow: its sides flare into the card's top edge and meet in a rounded tip.
    const CGFloat x = left + tip, height = arrow / 11.202;
    const CGFloat points[][2] = {{-15.9925, 0},     {-13.8933, 0},    {-11.8828, 0.846}, {-10.4152, 2.347},
                                 {-3.904, 9.007},   {-1.796, 11.163}, {1.661, 11.202},   {3.817, 9.094},
                                 {3.846, 9.065},    {3.875, 9.036},   {3.904, 9.007},    {10.415, 2.347},
                                 {11.883, 0.846},   {13.893, 0},      {15.993, 0}};
    CGPoint p[15];
    for (int i = 0; i < 15; i++) {
      p[i] = CGPointMake(x + points[i][0], top + points[i][1] * height);
    }
    CGPathAddLineToPoint(path, NULL, p[0].x, p[0].y);
    CGPathAddCurveToPoint(path, NULL, p[1].x, p[1].y, p[2].x, p[2].y, p[3].x, p[3].y);
    CGPathAddLineToPoint(path, NULL, p[4].x, p[4].y);
    CGPathAddCurveToPoint(path, NULL, p[5].x, p[5].y, p[6].x, p[6].y, p[7].x, p[7].y);
    CGPathAddCurveToPoint(path, NULL, p[8].x, p[8].y, p[9].x, p[9].y, p[10].x, p[10].y);
    CGPathAddLineToPoint(path, NULL, p[11].x, p[11].y);
    CGPathAddCurveToPoint(path, NULL, p[12].x, p[12].y, p[13].x, p[13].y, p[14].x, p[14].y);
  }
  OpenArcAddPopoverCorner(path, right, top, -1, -1, scale, NO);
  OpenArcAddPopoverCorner(path, right, bottom, -1, 1, scale, YES);
  OpenArcAddPopoverCorner(path, left, bottom, 1, 1, scale, NO);
  CGPathCloseSubpath(path);
  return path;
}

/// `path` filled in black on clear, `size` points at the screen's scale, drawn now: an image drawn on demand would
/// draw a path its caller has released by then.
static NSImage* OpenArcPathImage(CGPathRef path, NSSize size, CGFloat scale) {
  const size_t width = (size_t)ceil(size.width * scale), height = (size_t)ceil(size.height * scale);
  if (!width || !height) {
    return nil;
  }
  CGColorSpaceRef space = CGColorSpaceCreateDeviceRGB();
  CGContextRef context =
      CGBitmapContextCreate(NULL, width, height, 8, 0, space, (CGBitmapInfo)kCGImageAlphaPremultipliedLast);
  CGColorSpaceRelease(space);
  if (!context) {
    return nil;
  }
  CGContextScaleCTM(context, scale, scale);
  CGContextAddPath(context, path);
  CGContextSetRGBFillColor(context, 0, 0, 0, 1);
  CGContextFillPath(context);
  CGImageRef image = CGBitmapContextCreateImage(context);
  CGContextRelease(context);
  NSImage* result = image ? [[NSImage alloc] initWithCGImage:image size:size] : nil;
  CGImageRelease(image);
  return result;
}

static const void* OpenArcCornerMaskKey = &OpenArcCornerMaskKey;

/// A popover window's `_cornerMask`: the outline of its card it was given, else what its class draws.
static id OpenArcPopoverWindowCornerMask(id self, SEL _cmd) {
  id mask = objc_getAssociatedObject(self, OpenArcCornerMaskKey);
  if (mask) {
    return mask;
  }
  IMP inherited = OpenArcInheritedImplementation(self, _cmd, (IMP)OpenArcPopoverWindowCornerMask);
  return inherited ? ((id (*)(id, SEL))inherited)(self, _cmd) : nil;
}

/// Gives a popover's window the outline of its card as its corner mask, as `_NSPopoverWindow`'s frame does: the
/// window server shapes the window's shadow and the light rim it draws around a key window by it. Without one the rim
/// of a key popover runs along the window's rectangle, outside the card's corners and over its arrow. The window's
/// class answers `_cornerMask` from then on; a window of it without a mask keeps the one it had.
static void OpenArcSetPopoverCornerMask(NSWindow* window, NSImage* mask) {
  if (!OpenArcOverrideWindowMethod(window, NSSelectorFromString(@"_cornerMask"), (IMP)OpenArcPopoverWindowCornerMask)) {
    return;
  }
  objc_setAssociatedObject(window, OpenArcCornerMaskKey, mask, OBJC_ASSOCIATION_RETAIN_NONATOMIC);
  SEL changed = NSSelectorFromString(@"_cornerMaskChanged");
  if ([window respondsToSelector:changed]) {
    ((void (*)(id, SEL))objc_msgSend)(window, changed);
  }
}

/// Whether `OPENARC_SYSTEM_VERSION` names a macOS older than `major`, so the paths for older systems can be checked on
/// a newer Mac (`BrowserSystemVersion` in the app reads the same variable).
static BOOL OpenArcPretendsOlderThan(NSInteger major) {
  const char* pretended = getenv("OPENARC_SYSTEM_VERSION");
  return pretended && *pretended && atoi(pretended) > 0 && atoi(pretended) < major;
}

/// Behind a popover's card: the material `NSPopover` shows, in the card's outline with its arrow. On macOS 26 that is
/// the glass `NSPopover` draws (an `NSGlassEffectView` of its variant, in the popover's outline); before, the
/// popover material in a mask of the outline.
@interface OpenArcPopoverMaterialView : NSView
@property(nonatomic) CGFloat tip;
@property(nonatomic) CGFloat arrow;
@property(nonatomic, strong) NSView* material;
@end

@implementation OpenArcPopoverMaterialView

- (instancetype)initWithFrame:(NSRect)frame {
  if ((self = [super initWithFrame:frame])) {
    self.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
    Class glass = NSClassFromString(@"NSGlassEffectView");
    if (glass && !OpenArcPretendsOlderThan(26) && [glass instancesRespondToSelector:NSSelectorFromString(@"_setPath:")] &&
        [glass instancesRespondToSelector:NSSelectorFromString(@"set_variant:")]) {
      NSView* view = [[glass alloc] initWithFrame:self.bounds];
      // `NSPopover`'s own glass variant.
      ((void (*)(id, SEL, NSInteger))objc_msgSend)(view, NSSelectorFromString(@"set_variant:"), 20);
      [view setValue:@20 forKey:@"cornerRadius"];
      self.material = view;
    } else {
      NSVisualEffectView* view = [[NSVisualEffectView alloc] initWithFrame:self.bounds];
      view.material = NSVisualEffectMaterialPopover;
      view.blendingMode = NSVisualEffectBlendingModeBehindWindow;
      view.state = NSVisualEffectStateActive;
      self.material = view;
    }
    self.material.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
    [self addSubview:self.material];
  }
  return self;
}

- (NSView*)hitTest:(NSPoint)point {
  return nil;
}

- (void)reshape {
  NSRect bounds = self.bounds;
  if (NSIsEmptyRect(bounds)) {
    return;
  }
  CGPathRef path = OpenArcPopoverPath(bounds, self.tip, self.arrow);
  const CGFloat scale = self.window.backingScaleFactor ?: 2;
  NSImage* shape = OpenArcPathImage(path, bounds.size, scale);
  if ([self.material isKindOfClass:NSVisualEffectView.class]) {
    ((NSVisualEffectView*)self.material).maskImage = shape;
  } else {
    ((void (*)(id, SEL, CGPathRef))objc_msgSend)(self.material, NSSelectorFromString(@"_setPath:"), path);
  }
  CGPathRelease(path);
  if (self.window && shape && NSEqualSizes(bounds.size, self.window.frame.size)) {
    OpenArcSetPopoverCornerMask(self.window, shape);
  }
  [self.window invalidateShadow];
}

- (void)setFrameSize:(NSSize)size {
  [super setFrameSize:size];
  [self reshape];
}

@end

/// Puts `NSPopover`'s material behind what a popover's window draws (made with `oa_native_make_popover_window`), in
/// the outline of its card under an arrow `arrow` points tall at its top whose tip is `tip` points from the leading
/// edge; a negative `tip` draws no arrow. `appearance` is 1 for dark, 0 for light, -1 for the app's.
void oa_native_popover_material(void* view, double tip, double arrow, int appearance) {
  NSWindow* window = ((__bridge NSView*)view).window;
  NSView* content = window.contentView;
  if (!content) {
    return;
  }
  if (appearance >= 0) {
    window.appearance = [NSAppearance appearanceNamed:appearance ? NSAppearanceNameDarkAqua : NSAppearanceNameAqua];
  }
  OpenArcPopoverMaterialView* material = nil;
  for (NSView* subview in content.subviews) {
    if ([subview isKindOfClass:OpenArcPopoverMaterialView.class]) {
      material = (OpenArcPopoverMaterialView*)subview;
    }
  }
  if (!material) {
    material = [[OpenArcPopoverMaterialView alloc] initWithFrame:content.bounds];
    [content addSubview:material positioned:NSWindowBelow relativeTo:nil];
  }
  material.tip = tip;
  material.arrow = arrow;
  [material reshape];
}

/// Places the window holding `view` at `x`, `y` (its top left, in points from its display's top left, as GPUI counts
/// a window's bounds) with `width` by `height`, at once: a panel that grows keeps its top where it was. A child window
/// counts from its parent's display, where the caller measured it.
void oa_native_place_window(void* view, double x, double y, double width, double height) {
  NSWindow* window = ((__bridge NSView*)view).window;
  NSScreen* screen = window.parentWindow.screen ?: window.screen ?: NSScreen.screens.firstObject;
  if (!window || !screen) {
    return;
  }
  const NSRect display = screen.frame;
  const NSRect frame = NSMakeRect(NSMinX(display) + x, NSMaxY(display) - y - height, width, height);
  // After the caller's update: the window reports its new size to GPUI, which must not be busy then.
  dispatch_async(dispatch_get_main_queue(), ^{
    [window setFrame:frame display:YES];
    [window invalidateShadow];
  });
}

/// What lies behind a browser window, blurred under its theme, as the AppKit interface's `BrowserChromeBackgroundNSView`
/// draws it in its blurred mode: the HUD window's material in the dark, the sidebar's in the light, with their tint
/// (GPUI's own blurred background takes the tint away).
@interface OpenArcWindowBackdropView : NSVisualEffectView
@end

@implementation OpenArcWindowBackdropView
- (NSView*)hitTest:(NSPoint)point {
  return nil;
}
@end

@protocol OpenArcWindowThemeBridge
+ (void)applyTo:(NSView*)content base:(NSColor*)base theme:(NSString*)theme toward:(NSString*)toward progress:(CGFloat)progress;
@end

/// False for a standalone shell, where GPUI paints the theme itself.
bool oa_native_window_theme(void* view, uint32_t base, const char* theme, const char* toward, float progress) {
  Class bridge = NSClassFromString(@"OpenArcWindowTheme");
  NSView* content = ((__bridge NSView*)view).window.contentView;
  if (!content || ![bridge respondsToSelector:@selector(applyTo:base:theme:toward:progress:)]) return false;
  NSColor* fill = (base & 255) ? [NSColor colorWithSRGBRed:(base >> 24) / 255.0
                                                   green:((base >> 16) & 255) / 255.0
                                                    blue:((base >> 8) & 255) / 255.0
                                                   alpha:(base & 255) / 255.0] : nil;
  [(Class<OpenArcWindowThemeBridge>)bridge applyTo:content base:fill
                                            theme:[NSString stringWithUTF8String:theme]
                                           toward:[NSString stringWithUTF8String:toward]
                                         progress:progress];
  return true;
}

/// Puts the blur under what the window holding `view` draws (`blurred`), or takes it away; GPUI's window is to be
/// transparent while it shows.
void oa_native_window_backdrop(void* view, bool blurred, bool dark) {
  NSView* content = ((__bridge NSView*)view).window.contentView;
  OpenArcWindowBackdropView* backdrop = nil;
  for (NSView* subview in content.subviews) {
    if ([subview isKindOfClass:OpenArcWindowBackdropView.class]) {
      backdrop = (OpenArcWindowBackdropView*)subview;
    }
  }
  if (!blurred) {
    [backdrop removeFromSuperview];
    return;
  }
  if (!backdrop) {
    backdrop = [[OpenArcWindowBackdropView alloc] initWithFrame:content.bounds];
    backdrop.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
    backdrop.blendingMode = NSVisualEffectBlendingModeBehindWindow;
    backdrop.state = NSVisualEffectStateActive;
    [content addSubview:backdrop positioned:NSWindowBelow relativeTo:nil];
  }
  backdrop.material = dark ? NSVisualEffectMaterialHUDWindow : NSVisualEffectMaterialSidebar;
}

/// A view of the window's blurred background on its own, for a panel that floats over the page (the hidden sidebar
/// brought out), as `BrowserChromeBackgroundNSView` puts the window's material under it: retained, for GPUI to hold
/// as a native view.
void* oa_native_material_view_create(void) {
  OpenArcWindowBackdropView* view = [[OpenArcWindowBackdropView alloc] initWithFrame:NSMakeRect(0, 0, 100, 100)];
  view.blendingMode = NSVisualEffectBlendingModeBehindWindow;
  view.state = NSVisualEffectStateActive;
  view.material = NSVisualEffectMaterialSidebar;
  return (__bridge_retained void*)view;
}

/// The material the window's background takes in the dark or the light.
void oa_native_material_view_set_dark(void* view, bool dark) {
  NSVisualEffectView* effect = (__bridge NSVisualEffectView*)view;
  NSVisualEffectMaterial material = dark ? NSVisualEffectMaterialHUDWindow : NSVisualEffectMaterialSidebar;
  if (effect.material != material) effect.material = material;
}

/// Keeps the window holding `child` over the window holding `parent`, moving with it, as AppKit's child windows do:
/// at the parent's level and just above it, as AppKit's popovers and menus are, so it is covered where the parent is
/// (a pop-up window opens at the pop-up level, over every app, and on every desktop).
// The view's opacity, its subviews' (a page's) included.
void oa_native_set_view_alpha(void* view, double alpha) {
  NSView* target = (__bridge NSView*)view;
  if (target.alphaValue != alpha) target.alphaValue = alpha;
}

// The view inside `view` that has the keyboard takes it again: the window's first responder goes and comes back, so
// what follows a view gaining focus runs once more (the Chrome engine's hidden window following this one).
void oa_native_refocus_within(void* view) {
  NSView* holder = (__bridge NSView*)view;
  NSWindow* window = holder.window;
  NSResponder* responder = window.firstResponder;
  if (!window || ![responder isKindOfClass:NSView.class] || ![(NSView*)responder isDescendantOf:holder]) return;
  [window makeFirstResponder:nil];
  [window makeFirstResponder:responder];
}

void oa_native_attach_child_window(void* parent, void* child) {
  NSWindow* parentWindow = ((__bridge NSView*)parent).window;
  NSWindow* childWindow = ((__bridge NSView*)child).window;
  if (!parentWindow || !childWindow) {
    return;
  }
  // A pop-up of a window that draws while covered draws so too (its own window class, a panel's).
  if (OpenArcDrawsCovered) {
    OpenArcKeepDrawingCovered(childWindow);
  }
  OpenArcHidePopupTitlebar(childWindow);
  childWindow.level = parentWindow.level;
  childWindow.collectionBehavior &= ~NSWindowCollectionBehaviorCanJoinAllSpaces;
  if (childWindow.isVisible) {
    [childWindow orderWindow:NSWindowAbove relativeTo:parentWindow.windowNumber];
  }
  if (childWindow.parentWindow != parentWindow) {
    [childWindow.parentWindow removeChildWindow:childWindow];
    [parentWindow addChildWindow:childWindow ordered:NSWindowAbove];
  }
}

void oa_native_put_away_child_window(void* child) {
  NSWindow* childWindow = ((__bridge NSView*)child).window;
  [childWindow.parentWindow removeChildWindow:childWindow];
  [childWindow orderOut:nil];
}

void oa_native_bring_back_child_window(void* parent, void* child) {
  NSWindow* parentWindow = ((__bridge NSView*)parent).window;
  NSWindow* childWindow = ((__bridge NSView*)child).window;
  if (!parentWindow || !childWindow) {
    return;
  }
  if (childWindow.parentWindow != parentWindow) {
    [parentWindow addChildWindow:childWindow ordered:NSWindowAbove];
  }
  [childWindow orderWindow:NSWindowAbove relativeTo:parentWindow.windowNumber];
  [childWindow makeKeyWindow];
}

/// The trackpad's alignment tap, as a resize snapping to a width gives.
void oa_native_haptic_alignment(void) {
  [NSHapticFeedbackManager.defaultPerformer performFeedbackPattern:NSHapticFeedbackPatternAlignment
                                                   performanceTime:NSHapticFeedbackPerformanceTimeNow];
}

/// The trackpad's level-change tap, as a swipe past the last Space gives once a new one is ready.
void oa_native_haptic_level_change(void) {
  [NSHapticFeedbackManager.defaultPerformer performFeedbackPattern:NSHapticFeedbackPatternLevelChange
                                                   performanceTime:NSHapticFeedbackPerformanceTimeNow];
}

/// Takes the window out of full screen. AppKit ignores that while a sheet is up, such as the dialog a page left full
/// screen for, so the window then goes once its sheet is gone.
static void OALeaveFullScreen(NSWindow* window) {
  if (!(window.styleMask & NSWindowStyleMaskFullScreen)) {
    return;
  }
  if (!window.attachedSheet) {
    [window toggleFullScreen:nil];
    return;
  }
  __weak NSWindow* waiting = window;
  __block id observer = [NSNotificationCenter.defaultCenter
      addObserverForName:NSWindowDidEndSheetNotification
                  object:window
                   queue:nil
              usingBlock:^(__unused NSNotification* note) {
                [NSNotificationCenter.defaultCenter removeObserver:observer];
                observer = nil;
                OAPerformOnMainRunLoop(^{
                  OALeaveFullScreen(waiting);
                });
              }];
}

void oa_native_leave_full_screen(void* view) {
  NSWindow* window = ((__bridge NSView*)view).window;
  OAPerformOnMainRunLoop(^{
    OALeaveFullScreen(window);
  });
}

static void oa_native_apply_full_screen_shortcut(NSMenu *menu) {
  for (NSMenuItem *item in menu.itemArray) {
    if (item.action == @selector(toggleFullScreen:)) {
      item.keyEquivalent = @"f";
      item.keyEquivalentModifierMask = NSEventModifierFlagControl | NSEventModifierFlagCommand;
    }
    if (item.submenu) {
      oa_native_apply_full_screen_shortcut(item.submenu);
    }
  }
}

/// Whether a menu item is the Writing Tools submenu AppKit adds to an Edit menu by itself.
static BOOL OAIsWritingToolsItem(NSMenuItem* item) {
  for (NSMenuItem* entry in item.submenu.itemArray) {
    if (entry.action && [NSStringFromSelector(entry.action) rangeOfString:@"WritingTools"].location != NSNotFound) {
      return YES;
    }
  }
  return NO;
}

// Off in an installed site's app, whose menus leave Writing Tools where AppKit adds it.
static BOOL OAWritingToolsAfterFind = YES;

/// Puts Writing Tools right after Find, where AppKit puts it in an Edit menu whose items have its own actions: in the
/// shell's it lands at the end, after a separator of its own, which goes.
static void OAPlaceWritingTools(void) {
  if (!OAWritingToolsAfterFind) {
    return;
  }
  for (NSMenuItem* top in NSApp.mainMenu.itemArray) {
    NSMenu* menu = top.submenu;
    NSInteger tools = -1, find = -1;
    for (NSInteger index = 0; index < menu.numberOfItems; index++) {
      NSMenuItem* item = [menu itemAtIndex:index];
      if (item.submenu && OAIsWritingToolsItem(item)) {
        tools = index;
      } else if (item.submenu && [item.title isEqualToString:@"Find"]) {
        find = index;
      }
    }
    if (tools < 0 || find < 0) {
      continue;
    }
    if (tools != find + 1) {
      NSMenuItem* item = [menu itemAtIndex:tools];
      [menu removeItemAtIndex:tools];
      [menu insertItem:item atIndex:find < tools ? find + 1 : find];
    }
    // AppKit's own items come with a separator of their own, which can meet the menu's.
    for (NSInteger index = menu.numberOfItems - 1; index > 0; index--) {
      if ([menu itemAtIndex:index].isSeparatorItem && [menu itemAtIndex:index - 1].isSeparatorItem) {
        [menu removeItemAtIndex:index];
      }
    }
  }
}

/// Writing Tools after Find in the menus just set, and whenever AppKit adds it again.
void oa_native_place_writing_tools(void) {
  static dispatch_once_t once;
  dispatch_once(&once, ^{
    [NSNotificationCenter.defaultCenter
        addObserverForName:NSMenuDidAddItemNotification
                    object:nil
                     queue:nil
                usingBlock:^(NSNotification* note) {
                  NSMenu* menu = note.object;
                  NSInteger index = [note.userInfo[@"NSMenuItemIndex"] integerValue];
                  if (index < menu.numberOfItems && OAIsWritingToolsItem([menu itemAtIndex:index])) {
                    dispatch_async(dispatch_get_main_queue(), ^{
                      OAPlaceWritingTools();
                    });
                  }
                }];
  });
  dispatch_async(dispatch_get_main_queue(), ^{
    OAPlaceWritingTools();
  });
}

/// Leaves Writing Tools at the end of the Edit menu, after a separator, as AppKit adds it there to an installed site's
/// menus.
void oa_native_leave_writing_tools(void) {
  OAWritingToolsAfterFind = NO;
}

/// Full screen is Control-Command-F: AppKit gives its item Globe-F as the menus are set, so the shortcut is set again
/// after, as the AppKit interface's `applyFullScreenShortcut` does.
void oa_native_full_screen_shortcut(void) {
  if (NSApp.mainMenu) {
    oa_native_apply_full_screen_shortcut(NSApp.mainMenu);
  }
}

/// The app's defaults' flag under `key`, or `fallback` when it has none.
bool oa_native_defaults_bool(const char* key, bool fallback) {
  @autoreleasepool {
    NSString* name = [NSString stringWithUTF8String:key];
    id value = [NSUserDefaults.standardUserDefaults objectForKey:name];
    return value ? [NSUserDefaults.standardUserDefaults boolForKey:name] : fallback;
  }
}

void oa_native_set_defaults_bool(const char* key, bool value) {
  @autoreleasepool {
    [NSUserDefaults.standardUserDefaults setBool:value forKey:[NSString stringWithUTF8String:key]];
  }
}

/// A warning sheet on `view`'s window, as the AppKit interface asks before a move it cannot take back: `confirm`
/// first, `cancel` second and, when `suppression` is set, a box under them. `done` gets whether `confirm` was
/// chosen and whether the box was ticked, on the main thread.
void oa_native_confirm_sheet(void* view,
                             const char* title,
                             const char* message,
                             const char* confirm,
                             const char* cancel,
                             const char* suppression,
                             const char* icon,
                             bool destructive,
                             bool cancel_by_default,
                             void (*done)(void* context, bool confirmed, bool suppressed),
                             void* context) {
  OAAlert* alert = [[OAAlert alloc] init];
  alert.messageText = [NSString stringWithUTF8String:title];
  alert.informativeText = [NSString stringWithUTF8String:message];
  if (icon) {
    alert.symbolName = [NSString stringWithUTF8String:icon];
  }
  NSButton* action = [alert addButtonWithTitle:[NSString stringWithUTF8String:confirm]];
  action.hasDestructiveAction = destructive;
  // An empty second button leaves the alert with the first alone, as a message to acknowledge.
  if (cancel[0]) {
    NSButton* back = [alert addCancelButtonWithTitle:[NSString stringWithUTF8String:cancel]];
    if (cancel_by_default) {
      action.keyEquivalent = @"";
      back.keyEquivalent = @"\r";
    }
  }
  if (suppression) {
    alert.showsSuppressionButton = YES;
    alert.suppressionButton.title = [NSString stringWithUTF8String:suppression];
  }
  void (^finish)(NSModalResponse) = ^(NSModalResponse response) {
    done(context, response == NSAlertFirstButtonReturn, alert.suppressionButton.state == NSControlStateValueOn);
  };
  NSWindow* window = ((__bridge NSView*)view).window;
  if (window && !window.attachedSheet) {
    [alert beginSheetModalForWindow:window completionHandler:finish];
  } else {
    finish([alert runModal]);
  }
}

/// An alert with `buttons` (a line each, the first the default) as a sheet on the window holding `view` (a modal
/// alert while another sheet is up). The button at `cancel` answers Escape and `destructive` marks a red action
/// (-1 for neither role). `done` gets the index chosen.
void oa_native_choice_sheet(void* view, const char* title, const char* message, const char* buttons, int32_t cancel,
                           int32_t destructive, void (*done)(void* context, int32_t index), void* context) {
  OAAlert* alert = [[OAAlert alloc] init];
  alert.messageText = [NSString stringWithUTF8String:title];
  alert.informativeText = [NSString stringWithUTF8String:message];
  NSInteger index = 0;
  for (NSString* button in [[NSString stringWithUTF8String:buttons] componentsSeparatedByString:@"\n"]) {
    if (!button.length) {
      continue;
    }
    if (index == cancel) {
      [alert addCancelButtonWithTitle:button];
    } else {
      [alert addButtonWithTitle:button].hasDestructiveAction = index == destructive;
    }
    index++;
  }
  void (^finish)(NSModalResponse) = ^(NSModalResponse response) {
    NSInteger chosen = response - NSAlertFirstButtonReturn;
    done(context, (int32_t)(chosen >= 0 && chosen < index ? chosen : (cancel >= 0 ? cancel : 0)));
  };
  NSWindow* window = ((__bridge NSView*)view).window;
  if (window && !window.attachedSheet) {
    [alert beginSheetModalForWindow:window completionHandler:finish];
  } else {
    finish([alert runModal]);
  }
}

/// The app's defaults' list of strings under `key`, one a line ("" for none); the caller frees it with
/// `oa_native_free`.
char* oa_native_defaults_strings(const char* key) {
  @autoreleasepool {
    NSArray* values = [NSUserDefaults.standardUserDefaults stringArrayForKey:[NSString stringWithUTF8String:key]];
    return strdup([values ?: @[] componentsJoinedByString:@"\n"].UTF8String);
  }
}

/// Sets the app's defaults' list of strings under `key` from one a line.
void oa_native_set_defaults_strings(const char* key, const char* lines) {
  @autoreleasepool {
    NSString* text = [NSString stringWithUTF8String:lines];
    NSArray* values = text.length ? [text componentsSeparatedByString:@"\n"] : @[];
    [NSUserDefaults.standardUserDefaults setObject:values forKey:[NSString stringWithUTF8String:key]];
  }
}

/// Asks for a line of text in a modal alert, as the AppKit interface's `BrowserNativeMenus.prompt`: the text trimmed,
/// or NULL when cancelled or left empty. The caller frees it with `oa_native_free`.
char* oa_native_prompt(const char* title, const char* value) {
  @autoreleasepool {
    NSTextField* field = [OAAlert textFieldWithValue:[NSString stringWithUTF8String:value] placeholder:@""];
    OAAlert* alert = [[OAAlert alloc] init];
    alert.messageText = [NSString stringWithUTF8String:title];
    alert.accessoryView = field;
    [alert addButtonWithTitle:@"OK"];
    [alert addCancelButtonWithTitle:@"Cancel"];
    alert.window.initialFirstResponder = field;
    if ([alert runModal] != NSAlertFirstButtonReturn) {
      return NULL;
    }
    NSString* text = [field.stringValue stringByTrimmingCharactersInSet:NSCharacterSet.whitespaceAndNewlineCharacterSet];
    return text.length ? strdup(text.UTF8String) : NULL;
  }
}

/// `oa_native_prompt` with `message` under the title, as an alert's informative text.
char* oa_native_prompt_explained(const char* title, const char* message, const char* value) {
  @autoreleasepool {
    NSTextField* field = [OAAlert textFieldWithValue:[NSString stringWithUTF8String:value] placeholder:@""];
    OAAlert* alert = [[OAAlert alloc] init];
    alert.messageText = [NSString stringWithUTF8String:title];
    alert.informativeText = [NSString stringWithUTF8String:message];
    alert.accessoryView = field;
    [alert addButtonWithTitle:@"OK"];
    [alert addButtonWithTitle:@"Cancel"];
    alert.window.initialFirstResponder = field;
    if ([alert runModal] != NSAlertFirstButtonReturn) {
      return NULL;
    }
    NSString* text = [field.stringValue stringByTrimmingCharactersInSet:NSCharacterSet.whitespaceAndNewlineCharacterSet];
    return strdup(text.UTF8String);
  }
}

/// Asks for an address in a modal alert with `confirm`, `remove` and Cancel: `chosen` is 0, 1 or 2 for the button, and
/// the answer the field's text, trimmed. The caller frees it with `oa_native_free`.
char* oa_native_link_prompt(const char* title, const char* value, const char* placeholder, const char* confirm,
                            const char* remove, int32_t remove_last, int32_t* chosen) {
  @autoreleasepool {
    NSTextField* field = [OAAlert textFieldWithValue:[NSString stringWithUTF8String:value]
                                         placeholder:[NSString stringWithUTF8String:placeholder]];
    OAAlert* alert = [[OAAlert alloc] init];
    alert.messageText = [NSString stringWithUTF8String:title];
    alert.accessoryView = field;
    // The buttons in order, each with what it answers: 0 confirms, 1 removes, 2 cancels. An empty `remove` leaves
    // its button out.
    NSMutableArray<NSNumber*>* answers = [NSMutableArray arrayWithObject:@0];
    [alert addButtonWithTitle:[NSString stringWithUTF8String:confirm]];
    BOOL removes = remove[0] != 0;
    if (removes && !remove_last) {
      [alert addButtonWithTitle:[NSString stringWithUTF8String:remove]];
      [answers addObject:@1];
    }
    [alert addCancelButtonWithTitle:@"Cancel"];
    [answers addObject:@2];
    if (removes && remove_last) {
      [alert addButtonWithTitle:[NSString stringWithUTF8String:remove]];
      [answers addObject:@1];
    }
    alert.window.initialFirstResponder = field;
    NSInteger index = [alert runModal] - NSAlertFirstButtonReturn;
    *chosen = index >= 0 && index < (NSInteger)answers.count ? answers[index].intValue : 2;
    NSString* text = [field.stringValue stringByTrimmingCharactersInSet:NSCharacterSet.whitespaceAndNewlineCharacterSet];
    return strdup(text.UTF8String ?: "");
  }
}

/// Settings actions never replace an existing sheet or fall back to another window.
bool oa_native_can_present_sheet(void* view) {
  NSWindow* window = ((__bridge NSView*)view).window;
  return window.isVisible && !window.attachedSheet;
}

void oa_native_profile_name_sheet(void* view, const char* title, const char* value, const char* confirm,
                                  const char* cancel, void (*done)(void*, const char*), void* context) {
  NSView* owner = (__bridge NSView*)view;
  if (!oa_native_can_present_sheet(view)) {
    done(context, NULL);
    return;
  }
  NSString* name = [NSString stringWithUTF8String:value];
  NSTextField* field = [OAAlert textFieldWithValue:name placeholder:name];
  OAAlert* alert = [[OAAlert alloc] init];
  alert.messageText = [NSString stringWithUTF8String:title];
  alert.accessoryView = field;
  [alert addButtonWithTitle:[NSString stringWithUTF8String:confirm]];
  [alert addCancelButtonWithTitle:[NSString stringWithUTF8String:cancel]];
  alert.window.initialFirstResponder = field;
  __weak NSWindow* window = owner.window;
  __weak NSView* weakOwner = owner;
  [alert beginSheetModalForWindow:window
                completionHandler:^(NSModalResponse response) {
                  BOOL accepted = response == NSAlertFirstButtonReturn && window.isVisible && weakOwner.window == window;
                  done(context, accepted ? field.stringValue.UTF8String : NULL);
                }];
}

/// Asks for a name in a modal alert with `confirm` and Cancel, the field showing `placeholder` while empty: the text as
/// typed, "" when left empty, or NULL when cancelled. The caller frees it with `oa_native_free`.
char* oa_native_name_prompt(const char* title, const char* value, const char* placeholder, const char* confirm) {
  @autoreleasepool {
    NSTextField* field = [OAAlert textFieldWithValue:[NSString stringWithUTF8String:value]
                                         placeholder:[NSString stringWithUTF8String:placeholder]];
    OAAlert* alert = [[OAAlert alloc] init];
    alert.messageText = [NSString stringWithUTF8String:title];
    alert.accessoryView = field;
    [alert addButtonWithTitle:[NSString stringWithUTF8String:confirm]];
    [alert addCancelButtonWithTitle:@"Cancel"];
    alert.window.initialFirstResponder = field;
    if ([alert runModal] != NSAlertFirstButtonReturn) {
      return NULL;
    }
    return strdup(field.stringValue.UTF8String ?: "");
  }
}

/// A string the defaults hold under `key`, in `suite` (another app's domain, as com.apple.screencapture) or the
/// app's own when NULL; NULL when there is none. The caller frees it with `oa_native_free`.
char* oa_native_defaults_string(const char* suite, const char* key) {
  @autoreleasepool {
    NSUserDefaults* defaults =
        suite ? [[NSUserDefaults alloc] initWithSuiteName:[NSString stringWithUTF8String:suite]]
              : NSUserDefaults.standardUserDefaults;
    NSString* value = [defaults stringForKey:[NSString stringWithUTF8String:key]];
    return value.length ? strdup(value.UTF8String) : NULL;
  }
}

bool oa_native_is_picture(const char* path, bool extension_only) {
  @autoreleasepool {
    NSString* name = [NSString stringWithUTF8String:path];
    if (extension_only) {
      return [[UTType typeWithFilenameExtension:name] conformsToType:UTTypeImage];
    }
    NSURL* url = [NSURL fileURLWithPath:name];
    NSNumber* hidden = nil;
    UTType* type = nil;
    return [url getResourceValue:&hidden forKey:NSURLIsHiddenKey error:nil] && !hidden.boolValue &&
           [url getResourceValue:&type forKey:NSURLContentTypeKey error:nil] && [type conformsToType:UTTypeImage];
  }
}

/// The same ImageIO route for files and clipboard data, including orientation and camera formats.
uint8_t* oa_native_thumbnail_png(const char* path, const uint8_t* bytes, size_t count, int max_pixels, size_t* length) {
  @autoreleasepool {
    CGImageSourceRef source;
    if (path) {
      NSURL* url = [NSURL fileURLWithPath:[NSString stringWithUTF8String:path]];
      source = CGImageSourceCreateWithURL((__bridge CFURLRef)url, NULL);
    } else {
      NSData* data = [NSData dataWithBytesNoCopy:(void*)bytes length:count freeWhenDone:NO];
      source = CGImageSourceCreateWithData((__bridge CFDataRef)data, NULL);
    }
    if (!source) {
      return NULL;
    }
    NSDictionary* options = @{
      (id)kCGImageSourceCreateThumbnailFromImageAlways : @YES,
      (id)kCGImageSourceCreateThumbnailWithTransform : @YES,
      (id)kCGImageSourceShouldCacheImmediately : @YES,
      (id)kCGImageSourceThumbnailMaxPixelSize : @(max_pixels),
    };
    CGImageRef image = CGImageSourceCreateThumbnailAtIndex(source, 0, (__bridge CFDictionaryRef)options);
    CFRelease(source);
    if (!image) {
      return NULL;
    }
    NSMutableData* data = [NSMutableData data];
    CGImageDestinationRef destination =
        CGImageDestinationCreateWithData((__bridge CFMutableDataRef)data, CFSTR("public.png"), 1, NULL);
    if (destination) {
      CGImageDestinationAddImage(destination, image, NULL);
      CGImageDestinationFinalize(destination);
      CFRelease(destination);
    }
    CGImageRelease(image);
    if (data.length == 0) {
      return NULL;
    }
    uint8_t* bytes = malloc(data.length);
    memcpy(bytes, data.bytes, data.length);
    *length = data.length;
    return bytes;
  }
}

/// The icon Finder shows for files with this name extension, `points` a side at `scale` pixels a point, as PNG;
/// an unknown extension gets the plain document's. The caller frees it with `oa_native_free`.
uint8_t* oa_native_file_icon_png(const char* extension, double points, double scale, size_t* length) {
  @autoreleasepool {
    UTType* type = [UTType typeWithFilenameExtension:[NSString stringWithUTF8String:extension]] ?: UTTypeData;
    NSImage* icon = [NSWorkspace.sharedWorkspace iconForContentType:type];
    const NSInteger pixels = (NSInteger)ceil(points * scale);
    NSBitmapImageRep* bitmap = [[NSBitmapImageRep alloc] initWithBitmapDataPlanes:NULL
                                                                       pixelsWide:pixels
                                                                       pixelsHigh:pixels
                                                                    bitsPerSample:8
                                                                  samplesPerPixel:4
                                                                         hasAlpha:YES
                                                                         isPlanar:NO
                                                                   colorSpaceName:NSCalibratedRGBColorSpace
                                                                      bytesPerRow:0
                                                                     bitsPerPixel:0];
    bitmap.size = NSMakeSize(points, points);
    [NSGraphicsContext saveGraphicsState];
    NSGraphicsContext.currentContext = [NSGraphicsContext graphicsContextWithBitmapImageRep:bitmap];
    [icon drawInRect:NSMakeRect(0, 0, points, points)
            fromRect:NSZeroRect
           operation:NSCompositingOperationSourceOver
            fraction:1];
    [NSGraphicsContext restoreGraphicsState];
    NSData* png = [bitmap representationUsingType:NSBitmapImageFileTypePNG properties:@{}];
    if (!png.length) {
      return NULL;
    }
    uint8_t* bytes = malloc(png.length);
    memcpy(bytes, png.bytes, png.length);
    *length = png.length;
    return bytes;
  }
}

/// A file's QuickLook thumbnail, `points` a side at `scale` pixels a point, as PNG; NULL when QuickLook has none
/// (the caller shows the file's icon). Waits for QuickLook: call it off the main thread. The caller frees it with
/// `oa_native_free`.
uint8_t* oa_native_quick_look_thumbnail_png(const char* path, double points, double scale, size_t* length) {
  @autoreleasepool {
    NSURL* url = [NSURL fileURLWithPath:[NSString stringWithUTF8String:path]];
    QLThumbnailGenerationRequest* request =
        [[QLThumbnailGenerationRequest alloc] initWithFileAtURL:url
                                                           size:CGSizeMake(points, points)
                                                          scale:scale
                                            representationTypes:QLThumbnailGenerationRequestRepresentationTypeThumbnail];
    dispatch_semaphore_t done = dispatch_semaphore_create(0);
    __block CGImageRef image = NULL;
    [QLThumbnailGenerator.sharedGenerator
        generateBestRepresentationForRequest:request
                           completionHandler:^(QLThumbnailRepresentation* thumbnail, __unused NSError* error) {
                             if (thumbnail.CGImage) {
                               image = CGImageRetain(thumbnail.CGImage);
                             }
                             dispatch_semaphore_signal(done);
                           }];
    if (dispatch_semaphore_wait(done, dispatch_time(DISPATCH_TIME_NOW, 5 * NSEC_PER_SEC)) != 0 || !image) {
      return NULL;
    }
    NSMutableData* data = [NSMutableData data];
    CGImageDestinationRef destination =
        CGImageDestinationCreateWithData((__bridge CFMutableDataRef)data, CFSTR("public.png"), 1, NULL);
    if (destination) {
      CGImageDestinationAddImage(destination, image, NULL);
      CGImageDestinationFinalize(destination);
      CFRelease(destination);
    }
    CGImageRelease(image);
    if (data.length == 0) {
      return NULL;
    }
    uint8_t* bytes = malloc(data.length);
    memcpy(bytes, data.bytes, data.length);
    *length = data.length;
    return bytes;
  }
}

/// The files the preview panel shows, as the AppKit interface's `BrowserDownloadPreview`.
@interface OpenArcFilePreview : NSObject <QLPreviewPanelDataSource, QLPreviewPanelDelegate>
@property(nonatomic, copy) NSArray<NSURL*>* urls;
@property(nonatomic) NSInteger selectedIndex;
@end

@implementation OpenArcFilePreview

+ (instancetype)shared {
  static OpenArcFilePreview* preview;
  static dispatch_once_t once;
  dispatch_once(&once, ^{
    preview = [[OpenArcFilePreview alloc] init];
    preview.urls = @[];
  });
  return preview;
}

- (NSInteger)numberOfPreviewItemsInPreviewPanel:(QLPreviewPanel*)panel {
  return (NSInteger)self.urls.count;
}

- (id<QLPreviewItem>)previewPanel:(QLPreviewPanel*)panel previewItemAtIndex:(NSInteger)index {
  return index >= 0 && index < (NSInteger)self.urls.count ? self.urls[(NSUInteger)index] : nil;
}

- (void)showPanel {
  QLPreviewPanel* panel = [QLPreviewPanel sharedPreviewPanel];
  if (!self.urls.count || !panel) {
    return;
  }
  if (panel.visible && panel.dataSource == self) {
    [panel reloadData];
    panel.currentPreviewItemIndex = self.selectedIndex;
  } else {
    [panel updateController];
    [panel makeKeyAndOrderFront:nil];
  }
}

@end

// The panel takes its data source from the first object along the responder chain that accepts it; the app's
// delegate does while there are files to show.
static BOOL OpenArcAcceptsPreviewPanelControl(__unused id self, __unused SEL _cmd, __unused QLPreviewPanel* panel) {
  return OpenArcFilePreview.shared.urls.count > 0;
}

static void OpenArcBeginPreviewPanelControl(__unused id self, __unused SEL _cmd, QLPreviewPanel* panel) {
  OpenArcFilePreview* preview = OpenArcFilePreview.shared;
  panel.dataSource = preview;
  panel.delegate = preview;
  panel.currentPreviewItemIndex = preview.selectedIndex;
}

static void OpenArcEndPreviewPanelControl(__unused id self, __unused SEL _cmd, QLPreviewPanel* panel) {
  OpenArcFilePreview* preview = OpenArcFilePreview.shared;
  if (panel.dataSource == preview) {
    panel.dataSource = nil;
    panel.delegate = nil;
  }
  preview.urls = @[];
}

/// Shows files in the preview panel over the window, the one at `selected` first, with arrows to the others:
/// `paths` holds one path a line. Files no longer on disk are left out.
void oa_native_preview_files(const char* paths, long selected) {
  @autoreleasepool {
    NSArray<NSString*>* lines = [[NSString stringWithUTF8String:paths] componentsSeparatedByString:@"\n"];
    NSString* chosen = selected >= 0 && selected < (long)lines.count ? lines[(NSUInteger)selected] : nil;
    NSMutableArray<NSURL*>* urls = [NSMutableArray array];
    for (NSString* line in lines) {
      if (line.length && [NSFileManager.defaultManager fileExistsAtPath:line]) {
        [urls addObject:[NSURL fileURLWithPath:line]];
      }
    }
    if (!urls.count || ![QLPreviewPanel sharedPreviewPanel]) {
      return;
    }
    id delegate = NSApp.delegate;
    if (delegate && ![delegate respondsToSelector:@selector(acceptsPreviewPanelControl:)]) {
      Class owner = [delegate class];
      class_addMethod(owner, @selector(acceptsPreviewPanelControl:), (IMP)OpenArcAcceptsPreviewPanelControl, "c@:@");
      class_addMethod(owner, @selector(beginPreviewPanelControl:), (IMP)OpenArcBeginPreviewPanelControl, "v@:@");
      class_addMethod(owner, @selector(endPreviewPanelControl:), (IMP)OpenArcEndPreviewPanelControl, "v@:@");
    }
    OpenArcFilePreview* preview = OpenArcFilePreview.shared;
    preview.urls = urls;
    NSUInteger index = chosen ? [urls indexOfObject:[NSURL fileURLWithPath:chosen]] : NSNotFound;
    preview.selectedIndex = index == NSNotFound ? 0 : (NSInteger)index;
    // The panel waits for its first preview in a nested run loop, up to a deadline, and sizes itself for what it
    // shows by then. The preview arrives on the main queue, which that loop cannot drain while the shell's click
    // runs as a main-queue block: the panel would time out and keep the placeholder's smaller frame. It opens from
    // the run loop instead, as a click AppKit dispatches does.
    [NSObject cancelPreviousPerformRequestsWithTarget:preview selector:@selector(showPanel) object:nil];
    [preview performSelector:@selector(showPanel) withObject:nil afterDelay:0 inModes:@[ NSRunLoopCommonModes ]];
  }
}

/// The files Space previews while the pointer rests on a finished download's row (`oa_native_set_space_preview`), and
/// the one shown first; nil while no row is under the pointer.
static NSString* g_space_preview_paths = nil;
static long g_space_preview_selected = 0;

/// Space without modifiers, while the pointer rests on a finished download's row, previews it in Quick Look, as
/// Finder's Space does: a key monitor takes it before the page or a field sees it. Empty `paths` stops it.
void oa_native_set_space_preview(const char* paths, long selected) {
  static id monitor = nil;
  NSString* lines = paths ? [NSString stringWithUTF8String:paths] : nil;
  g_space_preview_paths = lines.length ? lines : nil;
  g_space_preview_selected = selected;
  if (monitor || !g_space_preview_paths) {
    return;
  }
  monitor = [NSEvent addLocalMonitorForEventsMatchingMask:NSEventMaskKeyDown
                                                  handler:^NSEvent*(NSEvent* event) {
                                                    NSEventModifierFlags flags =
                                                        event.modifierFlags & (NSEventModifierFlagCommand |
                                                                               NSEventModifierFlagControl |
                                                                               NSEventModifierFlagOption |
                                                                               NSEventModifierFlagShift);
                                                    if (!g_space_preview_paths || event.keyCode != 49 || flags ||
                                                        ([QLPreviewPanel sharedPreviewPanelExists] &&
                                                         [QLPreviewPanel sharedPreviewPanel].isVisible)) {
                                                      return event;
                                                    }
                                                    if (!event.isARepeat) {
                                                      oa_native_preview_files(g_space_preview_paths.UTF8String,
                                                                              g_space_preview_selected);
                                                    }
                                                    return nil;
                                                  }];
}

/// AppKit's Touch Bar finder watches `nextResponder` along the responder chain and stops watching on the next
/// display cycle. The shell's windows move native page views between holders and close pop-ups while that runs, and
/// AppKit then throws NSRangeException for a view it no longer watches, ending the app. Stopping a watch that is
/// already gone is harmless, so that one exception is swallowed there; any other still throws.
void oa_native_guard_touch_bar_finder(void) {
  static dispatch_once_t once;
  dispatch_once(&once, ^{
    Class observation = NSClassFromString(@"_NSTouchBarFinderObservation");
    Method invalidate = observation ? class_getInstanceMethod(observation, @selector(invalidate)) : NULL;
    if (!invalidate) {
      return;
    }
    typedef void (*Invalidate)(id, SEL);
    Invalidate original = (Invalidate)method_getImplementation(invalidate);
    method_setImplementation(invalidate, imp_implementationWithBlock(^(id self) {
                               @try {
                                 original(self, @selector(invalidate));
                               } @catch (NSException* exception) {
                                 if (![exception.name isEqualToString:NSRangeException]) {
                                   @throw;
                                 }
                               }
                             }));
  });
}

/// Takes the `quit` Apple event (the Dock's Quit, logout, an AppleScript `quit`) from NSApplication's own handler,
/// which calls `-terminate:` on NSApp: the Chrome engine's NSApp then closes Chrome's windows without the app's quit,
/// and GPUI's ends the process at once. `handle` runs the app's own quit instead.
@interface OpenArcQuitEventHandler : NSObject {
 @public
  void (*_handle)(void*);
  void* _context;
}
@end

@implementation OpenArcQuitEventHandler

- (void)handleQuitEvent:(__unused NSAppleEventDescriptor*)event
         withReplyEvent:(__unused NSAppleEventDescriptor*)reply {
  _handle(_context);
}

@end

void oa_native_on_quit_event(void (*handle)(void* context), void* context) {
  static OpenArcQuitEventHandler* handler;
  handler = [[OpenArcQuitEventHandler alloc] init];
  handler->_handle = handle;
  handler->_context = context;
  [NSAppleEventManager.sharedAppleEventManager setEventHandler:handler
                                                   andSelector:@selector(handleQuitEvent:withReplyEvent:)
                                                 forEventClass:kCoreEventClass
                                                    andEventID:kAEQuitApplication];
}

@protocol OpenArcGlobalHotKeyBridge
+ (void)configureWithHandler:(void (^)(void))handler;
+ (BOOL)isRegistered;
@end

/// New Small Window's shortcut from any app (Settings ▸ Links): the app's `OpenArcGlobalHotKey` holds the key while
/// the switch is on and follows the command's shortcut; `pressed` runs on the main thread for each press.
void oa_native_small_window_hot_key(void (*pressed)(void* context), void* context) {
  Class<OpenArcGlobalHotKeyBridge> bridge = (Class<OpenArcGlobalHotKeyBridge>)NSClassFromString(@"OpenArcGlobalHotKey");
  if (![(Class)bridge respondsToSelector:@selector(configureWithHandler:)]) {
    return;
  }
  [bridge configureWithHandler:^{
    pressed(context);
  }];
}

/// Whether the key is held now.
bool oa_native_small_window_hot_key_registered(void) {
  Class<OpenArcGlobalHotKeyBridge> bridge = (Class<OpenArcGlobalHotKeyBridge>)NSClassFromString(@"OpenArcGlobalHotKey");
  return [(Class)bridge respondsToSelector:@selector(isRegistered)] && [bridge isRegistered];
}

/// The system's share picker for `url` below the rect `x`, `y`, `width`, `height` of `view` (points from its top
/// left), as a Share button shows it.
void oa_native_share(void* view, double x, double y, double width, double height, const char* url) {
  NSView* host = (__bridge NSView*)view;
  NSString* text = [NSString stringWithUTF8String:url ?: ""];
  NSURL* address = [NSURL URLWithString:text];
  NSRect rect = NSMakeRect(x, host.isFlipped ? y : NSHeight(host.bounds) - y - height, width, height);
  NSSharingServicePicker* picker = [[NSSharingServicePicker alloc] initWithItems:@[ address ?: text ]];
  [picker showRelativeToRect:rect ofView:host preferredEdge:NSRectEdgeMinY];
}

/// Messages' compose window with the file at `path`, as the capture card's Send via Messages… does.
void oa_native_send_message(const char* path) {
  NSURL* file = [NSURL fileURLWithPath:@(path ?: "")];
  NSSharingService* service = [NSSharingService sharingServiceNamed:NSSharingServiceNameComposeMessage];
  if ([service canPerformWithItems:@[ file ]]) {
    [service performWithItems:@[ file ]];
  }
}

/// Opens the file at `path` in Preview, for its Markup; in the default app when Preview is missing.
void oa_native_open_in_preview(const char* path) {
  NSURL* file = [NSURL fileURLWithPath:@(path ?: "")];
  NSURL* preview = [NSWorkspace.sharedWorkspace URLForApplicationWithBundleIdentifier:@"com.apple.Preview"];
  if (preview) {
    [NSWorkspace.sharedWorkspace openURLs:@[ file ]
                     withApplicationAtURL:preview
                            configuration:[NSWorkspaceOpenConfiguration configuration]
                        completionHandler:nil];
  } else {
    [NSWorkspace.sharedWorkspace openURL:file];
  }
}

/// The system's certificate panel as a sheet on the window of `view`, with the chain of DER certificates, leaf
/// first, up to its root.
void oa_native_show_certificates(void* view, const uint8_t* const* certificates, const size_t* lengths, size_t count) {
  NSMutableArray* chain = [NSMutableArray array];
  for (size_t index = 0; index < count; index++) {
    CFDataRef data = CFDataCreate(NULL, certificates[index], (CFIndex)lengths[index]);
    SecCertificateRef certificate = SecCertificateCreateWithData(NULL, data);
    CFRelease(data);
    if (certificate) {
      [chain addObject:(__bridge_transfer id)certificate];
    }
  }
  if (chain.count == 0) {
    return;
  }
  NSWindow* window = ((__bridge NSView*)view).window;
  SFCertificatePanel* panel = [SFCertificatePanel sharedCertificatePanel] ?: [[SFCertificatePanel alloc] init];
  if (window) {
    [panel beginSheetForWindow:window
                 modalDelegate:nil
                didEndSelector:NULL
                   contextInfo:NULL
                  certificates:chain
                     showGroup:YES];
  } else {
    [panel runModalForCertificates:chain showGroup:YES];
  }
}

/// The transform that scales a layer by `scale` about `point` (in the layer's own coordinates).
static CATransform3D OpenArcScaleAbout(CALayer* layer, CGPoint point, CGFloat scale) {
  CGFloat dx = point.x - layer.anchorPoint.x * layer.bounds.size.width;
  CGFloat dy = point.y - layer.anchorPoint.y * layer.bounds.size.height;
  CATransform3D transform = CATransform3DMakeTranslation(dx, dy, 0);
  transform = CATransform3DScale(transform, scale, scale, 1);
  return CATransform3DTranslate(transform, -dx, -dy, 0);
}

/// The point `x`, `y` (points from the top left of the window holding `view`) in its content layer's coordinates.
static CGPoint OpenArcContentPoint(NSView* content, double x, double y) {
  return CGPointMake(x, content.isFlipped ? y : NSHeight(content.bounds) - y);
}

static const void* OpenArcPopoverTipKey = &OpenArcPopoverTipKey;

/// The window server's animation that orders a popover's window in or out, set up as `_NSPopoverWindow` sets up its
/// own: on its curve and durations, growing from or shrinking toward the arrow's tip instead of the window's center.
/// The whole window moves as one, its glass, shadow and rim with what it draws.
static id OpenArcPopoverWindowTransformAnimation(NSWindow* self, SEL _cmd, NSInteger ordering, NSInteger type,
                                                 id interrupting) {
  IMP inherited = OpenArcInheritedImplementation(self, _cmd, (IMP)OpenArcPopoverWindowTransformAnimation);
  id animation =
      inherited ? ((id (*)(id, SEL, NSInteger, NSInteger, id))inherited)(self, _cmd, ordering, type, interrupting) : nil;
  NSValue* tip = objc_getAssociatedObject(self, OpenArcPopoverTipKey);
  if (!animation || !tip) {
    return animation;
  }
  if (ordering >= NSWindowBelow && ordering <= NSWindowAbove) {
    static const double durations[] = {0.4937, 0.51566, 0.4937};
    const double duration =
        NSWorkspace.sharedWorkspace.accessibilityDisplayShouldReduceMotion ? 0.25 : durations[ordering + 1];
    if ([animation respondsToSelector:@selector(setDuration:)]) {
      ((void (*)(id, SEL, double))objc_msgSend)(animation, @selector(setDuration:), duration);
    }
    if ([animation respondsToSelector:@selector(setAnimationCurve:)]) {
      ((void (*)(id, SEL, NSInteger))objc_msgSend)(animation, @selector(setAnimationCurve:), 3);
    }
  }
  SEL anchor = NSSelectorFromString(@"setAnchorPoint:");
  if ([animation respondsToSelector:anchor]) {
    // The tip is kept from the window's top left; the anchor counts from its bottom left.
    const NSPoint point = tip.pointValue;
    ((void (*)(id, SEL, NSPoint))objc_msgSend)(animation, anchor,
                                               NSMakePoint(point.x, NSHeight(self.frame) - point.y));
  }
  return animation;
}

/// Shows a popover's window as a popover appears: the window server grows the whole window from the arrow's tip at
/// `x`, `y` (points from the window's top left) as it fades in, with the system popover's own animation, so its
/// glass, shadow and contents come as one. Without that animation it fades in.
void oa_native_popover_appear(void* view, double x, double y) {
  NSWindow* window = ((__bridge NSView*)view).window;
  SEL front = NSSelectorFromString(@"_setOrderFrontAnimationType:");
  SEL out = NSSelectorFromString(@"_setOrderOutAnimationType:");
  if ([window respondsToSelector:front] && [window respondsToSelector:out] &&
      OpenArcOverrideWindowMethod(
          window, NSSelectorFromString(@"_windowTransformAnimationForOrdering:animationType:interruptingAnimation:"),
          (IMP)OpenArcPopoverWindowTransformAnimation)) {
    objc_setAssociatedObject(window, OpenArcPopoverTipKey, [NSValue valueWithPoint:NSMakePoint(x, y)],
                             OBJC_ASSOCIATION_RETAIN_NONATOMIC);
    // `_NSPopoverWindow`'s animation types for ordering in and out.
    ((void (*)(id, SEL, NSInteger))objc_msgSend)(window, front, 18);
    // Ordered in again, the window takes that animation; a window not yet on screen takes it as it comes.
    NSWindow* parent = window.parentWindow;
    if (window.isVisible) {
      [parent removeChildWindow:window];
      [window orderOut:nil];
      if (parent) {
        [parent addChildWindow:window ordered:NSWindowAbove];
      } else {
        [window orderFront:nil];
      }
    }
    ((void (*)(id, SEL, NSInteger))objc_msgSend)(window, out, 19);
    return;
  }
  window.alphaValue = 0;
  [NSAnimationContext runAnimationGroup:^(NSAnimationContext* context) {
    context.duration = 0.15;
    context.timingFunction = [CAMediaTimingFunction functionWithName:kCAMediaTimingFunctionEaseOut];
    window.animator.alphaValue = 1;
  }];
}

/// A floating menu's window opening or closing as `BrowserFloatingMenu` animates one: what it draws scales between
/// 0.95 and 1 around its tail at `x`, `y` (points from the window's top left) over 0.1 s opening and 0.07 s closing,
/// and the window fades in over 0.05 s or out over 0.07 s, on the menu's ease; with Reduce Motion it shows or goes at
/// once. A closing window stays until the caller removes it.
static void OpenArcMenuMotion(void* view, double x, double y, BOOL opening) {
  NSWindow* window = ((__bridge NSView*)view).window;
  if (NSWorkspace.sharedWorkspace.accessibilityDisplayShouldReduceMotion) {
    window.alphaValue = opening ? 1 : 0;
    return;
  }
  NSView* content = window.contentView;
  content.wantsLayer = YES;
  CAMediaTimingFunction* ease = [CAMediaTimingFunction functionWithControlPoints:0.215:0.61:0.355:1];
  const CFTimeInterval duration = opening ? 0.1 : 0.07;
  CALayer* layer = content.layer;
  if (layer) {
    CATransform3D small = OpenArcScaleAbout(layer, OpenArcContentPoint(content, x, y), 0.95);
    CABasicAnimation* scale = [CABasicAnimation animationWithKeyPath:@"transform"];
    scale.fromValue = [NSValue valueWithCATransform3D:opening ? small : CATransform3DIdentity];
    scale.toValue = [NSValue valueWithCATransform3D:opening ? CATransform3DIdentity : small];
    scale.duration = duration;
    scale.timingFunction = ease;
    scale.fillMode = kCAFillModeForwards;
    scale.removedOnCompletion = opening;
    [layer addAnimation:scale forKey:@"openarc.menu"];
  }
  if (opening) {
    window.alphaValue = 0;
  }
  [NSAnimationContext runAnimationGroup:^(NSAnimationContext* context) {
    context.duration = opening ? 0.05 : duration;
    context.timingFunction = ease;
    window.animator.alphaValue = opening ? 1 : 0;
  }];
}

void oa_native_menu_appear(void* view, double x, double y) {
  OpenArcMenuMotion(view, x, y, YES);
}

void oa_native_menu_disappear(void* view, double x, double y) {
  OpenArcMenuMotion(view, x, y, NO);
}

/// Takes a popover's window away as a popover closes: one that appeared with `oa_native_popover_appear`'s animation
/// is ordered out with the system popover's, shrinking toward its arrow's tip as it fades, over about half a second;
/// another fades over `duration` seconds. The caller removes the window after.
void oa_native_popover_disappear(void* view, double x, double y, double duration) {
  (void)x;
  (void)y;
  NSWindow* window = ((__bridge NSView*)view).window;
  if (objc_getAssociatedObject(window, OpenArcPopoverTipKey)) {
    NSWindow* parent = window.parentWindow;
    [parent removeChildWindow:window];
    // The window it pointed from takes the keys back and comes forward as it goes; it stays over that window while it
    // shrinks away.
    if (parent) {
      window.level = parent.level + 1;
    }
    [window orderOut:nil];
    return;
  }
  [NSAnimationContext runAnimationGroup:^(NSAnimationContext* context) {
    context.duration = duration;
    context.timingFunction = [CAMediaTimingFunction functionWithName:kCAMediaTimingFunctionEaseOut];
    window.animator.alphaValue = 0;
  }];
}

/// Posted with the window an `openarc ui` click went to: the event monitors below see only the system's own clicks.
static NSNotificationName const OANativeClickNotification = @"OANativeClick";

void oa_native_note_click(void* view) {
  NSWindow* window = ((__bridge NSView*)view).window;
  if (window) {
    [NSNotificationCenter.defaultCenter postNotificationName:OANativeClickNotification object:window];
  }
}

/// Watches for what closes a transient popover: a click in another of the app's windows, Escape in any of them (a
/// page would take it first otherwise), or the app going to the background. `dismiss` runs once with `context`;
/// `release` frees `context` when the popover's window closes.
void oa_native_dismiss_on_outside_click(void* view,
                                        void (*dismiss)(void* context),
                                        void (*release)(void* context),
                                        void* context) {
  NSWindow* popover = ((__bridge NSView*)view).window;
  if (!popover) {
    release(context);
    return;
  }
  __block BOOL done = NO;
  __block id clicks = nil;
  __block id keys = nil;
  __block id resign = nil;
  __block id posted = nil;
  __block id closing = nil;
  void (^finish)(BOOL) = ^(BOOL dismissing) {
    if (done) {
      return;
    }
    done = YES;
    if (clicks) [NSEvent removeMonitor:clicks];
    if (keys) [NSEvent removeMonitor:keys];
    if (resign) [NSNotificationCenter.defaultCenter removeObserver:resign];
    if (posted) [NSNotificationCenter.defaultCenter removeObserver:posted];
    if (closing) [NSNotificationCenter.defaultCenter removeObserver:closing];
    if (dismissing) {
      dismiss(context);
    }
    release(context);
  };
  __weak NSWindow* weakPopover = popover;
  clicks = [NSEvent addLocalMonitorForEventsMatchingMask:NSEventMaskLeftMouseDown | NSEventMaskRightMouseDown |
                                                         NSEventMaskOtherMouseDown
                                                 handler:^NSEvent*(NSEvent* event) {
                                                   if (event.window != weakPopover) {
                                                     finish(YES);
                                                   }
                                                   return event;
                                                 }];
  keys = [NSEvent addLocalMonitorForEventsMatchingMask:NSEventMaskKeyDown
                                               handler:^NSEvent*(NSEvent* event) {
                                                 NSEventModifierFlags held =
                                                     event.modifierFlags & (NSEventModifierFlagCommand |
                                                                            NSEventModifierFlagControl |
                                                                            NSEventModifierFlagOption);
                                                 if (event.keyCode != 53 || held) {
                                                   return event;
                                                 }
                                                 finish(YES);
                                                 return nil;
                                               }];
  resign = [NSNotificationCenter.defaultCenter addObserverForName:NSApplicationDidResignActiveNotification
                                                           object:nil
                                                            queue:NSOperationQueue.mainQueue
                                                       usingBlock:^(__unused NSNotification* note) {
                                                         finish(YES);
                                                       }];
  posted = [NSNotificationCenter.defaultCenter addObserverForName:OANativeClickNotification
                                                           object:nil
                                                            queue:nil
                                                       usingBlock:^(NSNotification* note) {
                                                         if (note.object != weakPopover) {
                                                           finish(YES);
                                                         }
                                                       }];
  closing = [NSNotificationCenter.defaultCenter addObserverForName:NSWindowWillCloseNotification
                                                            object:popover
                                                             queue:NSOperationQueue.mainQueue
                                                        usingBlock:^(__unused NSNotification* note) {
                                                          finish(NO);
                                                        }];
}
