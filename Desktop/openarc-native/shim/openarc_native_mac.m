// The views a page sits in inside a GPUI window on macOS, for any engine.

#import <Cocoa/Cocoa.h>
#import <objc/runtime.h>

/// Holds one page's view in a GPUI window. GPUI makes it first responder when the page should have keyboard
/// input; it then gives first responder to the page's own view, the deepest one inside that takes it, as a click
/// on the page would.
@interface OpenArcPageContainerView : NSView
@end

@implementation OpenArcPageContainerView

- (instancetype)initWithFrame:(NSRect)frame {
  if ((self = [super initWithFrame:frame])) {
    self.autoresizesSubviews = YES;
  }
  return self;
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
void oa_native_order_window_back(void* view) {
  NSWindow* window = ((__bridge NSView*)view).window;
  const char* types = [[NSString stringWithFormat:@"%s@:", @encode(NSWindowOcclusionState)] UTF8String];
  class_replaceMethod(object_getClass(window), @selector(occlusionState), (IMP)AlwaysVisibleOcclusionState, types);
  [window orderBack:nil];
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
    // A template symbol draws in the tint it is given; black keeps only its coverage, which GPUI colors.
    NSImage* tinted = [image imageWithSymbolConfiguration:[NSImageSymbolConfiguration
                                                              configurationWithHierarchicalColor:NSColor.blackColor]];
    [(tinted ?: image) drawInRect:NSMakeRect(0, 0, size.width, size.height)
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
    *width = size.width;
    *height = size.height;
    *length = png.length;
    return bytes;
  }
}

void oa_native_free(void* bytes) {
  free(bytes);
}

/// Hides the system's close, minimize and zoom buttons of the window that holds `view`: the shell draws its own in
/// the sidebar, as the AppKit interface does.
void oa_native_hide_window_buttons(void* view) {
  NSWindow* window = ((__bridge NSView*)view).window;
  for (NSNumber* type in @[ @(NSWindowCloseButton), @(NSWindowMiniaturizeButton), @(NSWindowZoomButton) ]) {
    [window standardWindowButton:(NSWindowButton)type.integerValue].hidden = YES;
  }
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
