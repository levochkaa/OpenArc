// Developer Tools docked beside the page, as the AppKit interface docks them (`BrowserTabController`'s "Docked
// Developer Tools"): the engine opens the tools in a window of their own, which it hands over before it shows it
// (`openarc_chrome::set_devtools_shown`); the window becomes a borderless child of the browser window, laid out
// beside the page, with a handle on its inner edge that resizes the tools, resets them on a double click and docks
// them to another side from its menu.

#import <AppKit/AppKit.h>
#import <QuartzCore/QuartzCore.h>
#import <objc/runtime.h>

#include <stdbool.h>

/// What a docked tools window tells the shell: it closed, its handle was dragged to a point of the browser window, double-clicked,
/// or a side was chosen from its menu (0 right, 1 bottom, 2 left, 3 a window of their own).
typedef void (*OpenArcDevToolsEvent)(void* context, int kind, double x, double y);

enum { OpenArcDevToolsClosed = 0, OpenArcDevToolsDragged = 1, OpenArcDevToolsReset = 2, OpenArcDevToolsSide = 3 };

static const CGFloat OpenArcDevToolsHandleWidth = 5;
static char OpenArcDevToolsObserversKey;
// Views draws its own heading in fixed-size full-content dialogs, including both
// stages of extension installation. They have no native window controls.
static BOOL OpenArcChromeDialog(NSWindow* window) {
  if (![window isKindOfClass:NSWindow.class]) return NO;
  NSWindowStyleMask mask = NSWindowStyleMaskTitled | NSWindowStyleMaskFullSizeContentView;
  NSWindowStyleMask controls = NSWindowStyleMaskClosable | NSWindowStyleMaskResizable | NSWindowStyleMaskMiniaturizable;
  return (window.styleMask & (mask | controls)) == mask &&
         [window isKindOfClass:NSClassFromString(@"NativeWidgetMacNSWindow")];
}

static void OpenArcFitChromeDialog(NSWindow* window) {
  if (!window.titlebarAppearsTransparent || window.titleVisibility != NSWindowTitleHidden) {
    window.titleVisibility = NSWindowTitleHidden;
    window.titlebarAppearsTransparent = YES;
    window.titlebarSeparatorStyle = NSTitlebarSeparatorStyleNone;
  }
  if (!window.isVisible || window.isSheet || window.parentWindow) return;
  NSRect frame = window.frame;
  if (window.screen && NSContainsRect(window.screen.visibleFrame, frame)) return;
  // A bubble anchored to Chromium's missing toolbar can end up centred on
  // the display origin. Use the front browser window, including on a second screen.
  NSWindow* owner = nil;
  for (NSWindow* candidate in NSApp.orderedWindows) {
    if ([candidate isKindOfClass:NSClassFromString(@"GPUIWindow")] && candidate.screen &&
        candidate.level == NSNormalWindowLevel && !candidate.parentWindow) {
      owner = candidate;
      break;
    }
  }
  NSScreen* screen = owner.screen ?: window.screen ?: NSScreen.mainScreen;
  if (!screen) return;
  NSRect area = screen.visibleFrame;
  NSRect anchor = owner ? owner.frame : area;
  CGFloat x = round(NSMidX(anchor) - NSWidth(frame) / 2);
  CGFloat y = NSMaxY(anchor) - NSHeight(frame) - 16;
  NSPoint origin = NSMakePoint(MAX(NSMinX(area), MIN(x, NSMaxX(area) - NSWidth(frame))),
                               MAX(NSMinY(area), MIN(y, NSMaxY(area) - NSHeight(frame))));
  if (!NSEqualPoints(frame.origin, origin)) [window setFrameOrigin:origin];
}

/// The frame the shell laid the tools at, which they keep: the engine sets its window's saved bounds after it shows.
static char OpenArcDevToolsFrameKey;

@interface OpenArcDevToolsHandle : NSView
@property(nonatomic) OpenArcDevToolsEvent event;
@property(nonatomic) void* context;
@property(nonatomic) BOOL vertical;
@property(nonatomic) int side;
@end

@implementation OpenArcDevToolsHandle

- (BOOL)mouseDownCanMoveWindow {
  return NO;
}

- (BOOL)acceptsFirstMouse:(NSEvent*)event {
  return YES;
}

- (void)resetCursorRects {
  [self addCursorRect:self.bounds cursor:self.vertical ? NSCursor.resizeUpDownCursor : NSCursor.resizeLeftRightCursor];
}

- (void)mouseDown:(NSEvent*)event {
  if (event.clickCount == 2) {
    self.event(self.context, OpenArcDevToolsReset, 0, 0);
  }
}

// The point in the browser window, from its content's top left.
- (void)mouseDragged:(NSEvent*)event {
  NSWindow* parent = self.window.parentWindow;
  if (!parent) return;
  NSPoint screen = [self.window convertPointToScreen:event.locationInWindow];
  NSView* content = parent.contentView;
  NSPoint point = [content convertPoint:[parent convertPointFromScreen:screen] fromView:nil];
  self.event(self.context, OpenArcDevToolsDragged, point.x,
             content.isFlipped ? point.y : NSHeight(content.bounds) - point.y);
}

- (void)chooseSide:(NSMenuItem*)item {
  self.event(self.context, OpenArcDevToolsSide, item.tag, 0);
}

// The edge menu: Dock to Right, Bottom or Left, then Undock (`BrowserDevToolsDockMenu`).
- (NSMenu*)menuForEvent:(NSEvent*)event {
  NSMenu* menu = [[NSMenu alloc] init];
  NSArray<NSString*>* titles = @[ @"Dock to Right", @"Dock to Bottom", @"Dock to Left", @"Undock into Separate Window" ];
  for (NSInteger side = 0; side < (NSInteger)titles.count; side++) {
    if (side == 3) {
      [menu addItem:NSMenuItem.separatorItem];
    }
    NSMenuItem* item = [menu addItemWithTitle:titles[side] action:@selector(chooseSide:) keyEquivalent:@""];
    item.target = self;
    item.tag = side;
    item.state = side == self.side ? NSControlStateValueOn : NSControlStateValueOff;
  }
  return menu;
}

@end

static void OpenArcDevToolsTitleBar(NSWindow* window, BOOL hidden) {
  for (NSView* view in window.contentView.superview.subviews) {
    if ([NSStringFromClass(view.class) isEqualToString:@"NSTitlebarContainerView"]) {
      view.hidden = hidden;
    }
  }
}

static OpenArcDevToolsHandle* OpenArcDevToolsHandleOf(NSWindow* window) {
  for (NSView* view in window.contentView.superview.subviews) {
    if ([view isKindOfClass:OpenArcDevToolsHandle.class]) return (OpenArcDevToolsHandle*)view;
  }
  return nil;
}

/// Waits for the tools window the engine opens after a request (CEF's, or the Chrome engine's titled views window,
/// unlike its bubbles), for up to 3 s; `found` gets it, or NULL.
void oa_devtools_expect(void (*found)(void* context, void* window), void* context) {
  NSSet<NSWindow*>* before = [NSSet setWithArray:NSApp.windows];
  __block int attempt = 0;
  __block void (^look)(void);
  __block void (^retained)(void);
  look = ^{
    Class cef = NSClassFromString(@"CefNSWindow");
    Class chrome = NSClassFromString(@"NativeWidgetMacNSWindow");
    for (NSWindow* window in NSApp.windows) {
      if ([before containsObject:window] || !window.isVisible) continue;
      BOOL tools = (cef && [window isKindOfClass:cef]) ||
                   (chrome && [window isKindOfClass:chrome] && (window.styleMask & NSWindowStyleMaskTitled));
      if (!tools || OpenArcChromeDialog(window)) continue;
      found(context, (__bridge void*)window);
      retained = nil;
      return;
    }
    if (++attempt > 150) {
      found(context, NULL);
      retained = nil;
      return;
    }
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 20 * NSEC_PER_MSEC), dispatch_get_main_queue(), retained);
  };
  retained = look;
  dispatch_async(dispatch_get_main_queue(), look);
}

/// Where tools the engine opened without a request go (`oa_devtools_watch`).
static void (*OpenArcDevToolsSeen)(void* context, void* window, const char* title);
static void* OpenArcDevToolsSeenContext;
static NSHashTable<NSWindow*>* OpenArcDevToolsWatched;

/// A shown tools window of the engine's that is not docked: CEF's, or the Chrome engine's titled views window. A
/// docked one keeps its observers, after it closed too; undocking takes them.
static BOOL OpenArcDevToolsUndocked(NSWindow* window) {
  if (![window isKindOfClass:NSWindow.class] || !window.isVisible ||
      objc_getAssociatedObject(window, &OpenArcDevToolsObserversKey) != nil) {
    return NO;
  }
  Class cef = NSClassFromString(@"CefNSWindow");
  Class chrome = NSClassFromString(@"NativeWidgetMacNSWindow");
  return (cef && [window isKindOfClass:cef]) ||
         (chrome && [window isKindOfClass:chrome] && (window.styleMask & NSWindowStyleMaskTitled));
}

/// Hands a tools window to the shell with its title, then again as the title changes, for up to 3 s: the frontend
/// names the page in it once it has loaded.
static void OpenArcDevToolsConsider(NSWindow* window, int attempt, NSString* told) {
  if (!OpenArcDevToolsSeen || !OpenArcDevToolsUndocked(window) || OpenArcChromeDialog(window)) {
    [OpenArcDevToolsWatched removeObject:window];
    return;
  }
  if (attempt == 0) {
    if ([OpenArcDevToolsWatched containsObject:window]) return;
    [OpenArcDevToolsWatched addObject:window];
  }
  NSString* title = window.title ?: @"";
  if (![title isEqualToString:told]) {
    OpenArcDevToolsSeen(OpenArcDevToolsSeenContext, (__bridge void*)window, title.UTF8String);
  }
  if (attempt >= 150) {
    [OpenArcDevToolsWatched removeObject:window];
    return;
  }
  __weak NSWindow* weakWindow = window;
  dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 20 * NSEC_PER_MSEC), dispatch_get_main_queue(), ^{
    NSWindow* tools = weakWindow;
    if (tools) OpenArcDevToolsConsider(tools, attempt + 1, title);
  });
}

/// Tools the engine opens without a request of the shell's (the Chrome engine's own page menu's Inspect, or tools
/// that came after `oa_devtools_expect` stopped waiting): `seen` gets each shown, undocked tools window with its
/// title, on the main thread. Set once.
void oa_devtools_watch(void (*seen)(void* context, void* window, const char* title), void* context) {
  if (OpenArcDevToolsSeen) return;
  OpenArcDevToolsSeen = seen;
  OpenArcDevToolsSeenContext = context;
  OpenArcDevToolsWatched = [NSHashTable weakObjectsHashTable];
  void (^shown)(NSNotification*) = ^(NSNotification* note) {
    if (OpenArcChromeDialog(note.object)) {
      OpenArcFitChromeDialog(note.object);
      return;
    }
    OpenArcDevToolsConsider(note.object, 0, nil);
  };
  NSNotificationCenter* center = NSNotificationCenter.defaultCenter;
  // Chromium can move a bubble again after ordering it. A background dialog
  // might never become key or change occlusion state.
  void (^arranged)(NSNotification*) = ^(NSNotification* note) {
    if (OpenArcChromeDialog(note.object)) OpenArcFitChromeDialog(note.object);
  };
  [center addObserverForName:NSWindowDidMoveNotification object:nil queue:nil usingBlock:arranged];
  [center addObserverForName:NSWindowDidResizeNotification object:nil queue:nil usingBlock:arranged];
  [center addObserverForName:NSWindowDidUpdateNotification object:nil queue:nil usingBlock:arranged];
  // The engine shows them as the key window, or behind others (a copy started with --no-activate).
  [center addObserverForName:NSWindowDidBecomeKeyNotification object:nil queue:nil usingBlock:shown];
  [center addObserverForName:NSWindowDidChangeOcclusionStateNotification object:nil queue:nil usingBlock:shown];
}

/// Hands every tools window of their own to the shell again, as a side is chosen for them.
void oa_devtools_rescan(void) {
  for (NSWindow* window in NSApp.windows) {
    OpenArcDevToolsConsider(window, 0, nil);
  }
}

/// A click in docked tools acts at once, as in one window with the page: the tools take the keyboard before the click
/// reaches them, where AppKit would spend it on making their window key.
static void OpenArcDevToolsWatchClicks(void) {
  static id monitor;
  if (monitor) return;
  monitor = [NSEvent addLocalMonitorForEventsMatchingMask:NSEventMaskLeftMouseDown | NSEventMaskRightMouseDown
                                                  handler:^NSEvent*(NSEvent* event) {
                                                    NSWindow* window = event.window;
                                                    if (window && !window.isKeyWindow && window.parentWindow &&
                                                        objc_getAssociatedObject(window, &OpenArcDevToolsObserversKey) &&
                                                        window.canBecomeKeyWindow) {
                                                      [window makeKeyWindow];
                                                    }
                                                    return event;
                                                  }];
}

/// Makes the tools window a borderless one with the handle on its edge; `event` hears of it from then on.
void oa_devtools_dock(void* tools, OpenArcDevToolsEvent event, void* context) {
  NSWindow* window = (__bridge NSWindow*)tools;
  OpenArcDevToolsWatchClicks();
  // The engine's frame view always draws a title bar; a full-size content view under a hidden one leaves only the
  // tools.
  window.styleMask = NSWindowStyleMaskBorderless | NSWindowStyleMaskFullSizeContentView;
  window.titlebarAppearsTransparent = YES;
  window.titleVisibility = NSWindowTitleHidden;
  OpenArcDevToolsTitleBar(window, YES);
  window.hasShadow = NO;
  window.opaque = NO;
  window.backgroundColor = NSColor.clearColor;
  window.excludedFromWindowsMenu = YES;
  NSView* frameView = window.contentView.superview;
  OpenArcDevToolsHandle* handle = OpenArcDevToolsHandleOf(window) ?: [[OpenArcDevToolsHandle alloc] init];
  handle.event = event;
  handle.context = context;
  [frameView addSubview:handle positioned:NSWindowAbove relativeTo:nil];
  NSNotificationCenter* center = NSNotificationCenter.defaultCenter;
  for (id observer in objc_getAssociatedObject(window, &OpenArcDevToolsObserversKey)) {
    [center removeObserver:observer];
  }
  id closed = [center addObserverForName:NSWindowWillCloseNotification
                      object:window
                       queue:nil
                  usingBlock:^(NSNotification* __unused note) {
                    event(context, OpenArcDevToolsClosed, 0, 0);
                  }];
  // The browser window stays main while the tools have the keyboard, so it still looks active, as one window would.
  __weak NSWindow* weakWindow = window;
  id main = [center addObserverForName:NSWindowDidBecomeMainNotification
                      object:window
                       queue:nil
                  usingBlock:^(NSNotification* __unused note) {
                    dispatch_async(dispatch_get_main_queue(), ^{
                      [weakWindow.parentWindow makeMainWindow];
                    });
                  }];
  void (^keep)(NSNotification*) = ^(NSNotification* __unused note) {
    dispatch_async(dispatch_get_main_queue(), ^{
      NSWindow* tools = weakWindow;
      NSValue* wanted = objc_getAssociatedObject(tools, &OpenArcDevToolsFrameKey);
      if (tools.parentWindow && wanted && !NSEqualRects(tools.frame, wanted.rectValue)) {
        [tools setFrame:wanted.rectValue display:YES];
      }
    });
  };
  id resized = [center addObserverForName:NSWindowDidResizeNotification object:window queue:nil usingBlock:keep];
  id moved = [center addObserverForName:NSWindowDidMoveNotification object:window queue:nil usingBlock:keep];
  objc_setAssociatedObject(window, &OpenArcDevToolsObserversKey, @[ closed, main, resized, moved ],
                           OBJC_ASSOCIATION_RETAIN);
  // The tools were main before they were docked.
  if (window.isMainWindow) [window.parentWindow makeMainWindow];
}

/// Lays the tools at `x`, `y`, `width`, `height` of the window holding `view` (points from its content's top left),
/// a child of that window just above it, the handle on the edge facing the page (`side` 0 right, 1 bottom, 2 left),
/// rounding the corners in `corners` (1 top left, 2 top right, 4 bottom left, 8 bottom right) to `radius`.
void oa_devtools_place(void* tools, void* view, double x, double y, double width, double height, int side,
                       double radius, int corners) {
  NSWindow* window = (__bridge NSWindow*)tools;
  NSWindow* parent = ((__bridge NSView*)view).window;
  if (!parent) return;
  // From the top left of the window's content view, which covers the window under its transparent title bar.
  NSView* content = parent.contentView;
  NSRect inContent =
      content.isFlipped ? NSMakeRect(x, y, width, height) : NSMakeRect(x, NSHeight(content.bounds) - y - height, width, height);
  NSRect frame = [parent convertRectToScreen:[content convertRect:inContent toView:nil]];
  objc_setAssociatedObject(window, &OpenArcDevToolsFrameKey, [NSValue valueWithRect:frame], OBJC_ASSOCIATION_RETAIN);
  if (!NSEqualRects(window.frame, frame)) [window setFrame:frame display:YES];
  // Tools the engine handed over before it showed them come on screen invisible until laid out here.
  if (window.alphaValue < 1) window.alphaValue = 1;
  NSView* frameView = window.contentView.superview;
  OpenArcDevToolsHandle* handle = OpenArcDevToolsHandleOf(window);
  if (handle) {
    NSRect bounds = frameView.bounds;
    CGFloat size = OpenArcDevToolsHandleWidth;
    handle.side = side;
    handle.vertical = side == 1;
    switch (side) {
      case 1:
        handle.frame = NSMakeRect(0, frameView.isFlipped ? 0 : NSHeight(bounds) - size, NSWidth(bounds), size);
        handle.autoresizingMask = NSViewWidthSizable | (frameView.isFlipped ? NSViewMaxYMargin : NSViewMinYMargin);
        break;
      case 2:
        handle.frame = NSMakeRect(NSWidth(bounds) - size, 0, size, NSHeight(bounds));
        handle.autoresizingMask = NSViewHeightSizable | NSViewMinXMargin;
        break;
      default:
        handle.frame = NSMakeRect(0, 0, size, NSHeight(bounds));
        handle.autoresizingMask = NSViewHeightSizable | NSViewMaxXMargin;
        break;
    }
    [window invalidateCursorRectsForView:handle];
  }
  frameView.wantsLayer = YES;
  CALayer* layer = frameView.layer;
  // The layer's MaxY is its top unless it renders flipped.
  BOOL flipped = layer.contentsAreFlipped;
  CACornerMask mask = 0;
  if (corners & 1) mask |= flipped ? kCALayerMinXMinYCorner : kCALayerMinXMaxYCorner;
  if (corners & 2) mask |= flipped ? kCALayerMaxXMinYCorner : kCALayerMaxXMaxYCorner;
  if (corners & 4) mask |= flipped ? kCALayerMinXMaxYCorner : kCALayerMinXMinYCorner;
  if (corners & 8) mask |= flipped ? kCALayerMaxXMaxYCorner : kCALayerMaxXMinYCorner;
  CGFloat cornerRadius = mask ? radius : 0;
  if (layer.cornerRadius != cornerRadius || layer.maskedCorners != mask) {
    [CATransaction begin];
    [CATransaction setDisableActions:YES];
    layer.cornerRadius = cornerRadius;
    layer.maskedCorners = mask;
    layer.masksToBounds = cornerRadius > 0;
    [CATransaction commit];
  }
  if (window.parentWindow != parent) {
    [window.parentWindow removeChildWindow:window];
    [parent addChildWindow:window ordered:NSWindowAbove];
  }
  if (!window.isVisible) [window orderWindow:NSWindowAbove relativeTo:parent.windowNumber];
}

/// Puts the tools of a tab not on screen away, keeping them.
void oa_devtools_hide(void* tools) {
  NSWindow* window = (__bridge NSWindow*)tools;
  [window.parentWindow removeChildWindow:window];
  if (window.isVisible) [window orderOut:nil];
}

/// The tools become a window of their own again, 800 by 600 over the middle of the browser window.
void oa_devtools_undock(void* tools) {
  NSWindow* window = (__bridge NSWindow*)tools;
  for (id observer in objc_getAssociatedObject(window, &OpenArcDevToolsObserversKey)) {
    [NSNotificationCenter.defaultCenter removeObserver:observer];
  }
  objc_setAssociatedObject(window, &OpenArcDevToolsObserversKey, nil, OBJC_ASSOCIATION_RETAIN);
  objc_setAssociatedObject(window, &OpenArcDevToolsFrameKey, nil, OBJC_ASSOCIATION_RETAIN);
  NSWindow* parent = window.parentWindow;
  [parent removeChildWindow:window];
  [OpenArcDevToolsHandleOf(window) removeFromSuperview];
  window.styleMask = NSWindowStyleMaskTitled | NSWindowStyleMaskClosable | NSWindowStyleMaskMiniaturizable |
                     NSWindowStyleMaskResizable;
  OpenArcDevToolsTitleBar(window, NO);
  window.titleVisibility = NSWindowTitleVisible;
  window.titlebarAppearsTransparent = NO;
  window.hasShadow = YES;
  window.opaque = YES;
  window.backgroundColor = NSColor.windowBackgroundColor;
  window.excludedFromWindowsMenu = NO;
  window.alphaValue = 1;
  CALayer* layer = window.contentView.superview.layer;
  layer.cornerRadius = 0;
  layer.masksToBounds = NO;
  NSRect frame = NSMakeRect(0, 0, 800, 600);
  if (parent) frame.origin = NSMakePoint(NSMidX(parent.frame) - 400, NSMidY(parent.frame) - 300);
  [window setFrame:frame display:YES];
  [window makeKeyAndOrderFront:nil];
}
