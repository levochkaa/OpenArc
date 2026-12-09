// The app's windows among the screen's: the Window menu's list, oldest first as the AppKit interface lists it, and
// which window lies on top at a point.

#import <Cocoa/Cocoa.h>

/// Puts the app's windows in the Window menu in the order they opened. AppKit lists them anew, front window first,
/// whenever the app sets its menus, which the shell does as the front window changes.
void oa_native_order_windows_menu(void) {
  dispatch_async(dispatch_get_main_queue(), ^{
    NSMenu* menu = NSApp.windowsMenu;
    if (!menu) {
      return;
    }
    NSMutableArray<NSWindow*>* listed = [NSMutableArray array];
    for (NSMenuItem* item in menu.itemArray) {
      if ([item.target isKindOfClass:NSWindow.class] && item.action == @selector(makeKeyAndOrderFront:)) {
        [listed addObject:item.target];
      }
    }
    // Window numbers grow as windows open.
    NSArray<NSWindow*>* ordered = [listed sortedArrayUsingComparator:^NSComparisonResult(NSWindow* a, NSWindow* b) {
      return [@(a.windowNumber) compare:@(b.windowNumber)];
    }];
    if ([ordered isEqualToArray:listed]) {
      return;
    }
    for (NSWindow* window in ordered) {
      [NSApp removeWindowsItem:window];
    }
    for (NSWindow* window in ordered) {
      [NSApp addWindowsItem:window title:window.title filename:NO];
    }
  });
}

/// Makes the window holding `view` key when none of the app's windows is, as AppKit makes the next window key when
/// the key one closes: in front with it while the app is active, without ordering it while the app is behind.
bool oa_native_make_key_if_none(void* view) {
  NSWindow* window = ((__bridge NSView*)view).window;
  if (NSApp.keyWindow != nil || !window.isVisible) {
    return false;
  }
  if (NSApp.isActive) {
    [window makeKeyAndOrderFront:nil];
  } else {
    [window makeKeyWindow];
  }
  return true;
}

/// The window number of the window holding `view`.
long oa_native_window_number(void* view) {
  return ((__bridge NSView*)view).window.windowNumber;
}

/// The number of the top window at a point (GPUI's coordinates), any app's: 0 where none is. A child window of this
/// app's, such as docked Developer Tools or a Peek card, counts as the window it belongs to.
long oa_native_window_number_at(double x, double y) {
  NSScreen* primary = NSScreen.screens.firstObject;
  const NSPoint point = NSMakePoint(x, primary ? NSMaxY(primary.frame) - y : y);
  const NSInteger number = [NSWindow windowNumberAtPoint:point belowWindowWithWindowNumber:0];
  NSWindow* window = [NSApp windowWithWindowNumber:number];
  while (window.parentWindow != nil) {
    window = window.parentWindow;
  }
  return window != nil ? window.windowNumber : number;
}
