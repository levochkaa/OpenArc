// What Max's 5-Second Previews watch in the whole app, as the AppKit interface's local event monitors do
// (`BrowserMaxOverlays`): Shift going down or up, and the keys, scrolls and clicks that close a preview, whichever
// view of the window has them (a page's native view takes them before the shell sees them).

#import <Cocoa/Cocoa.h>

#include <stdbool.h>

/// `kind`: 0 the modifier keys changed, 1 a key went down, 2 a scroll, 3 a click. `x` and `y` are the event's place
/// in its window's content, points from its top left. Answers whether the event stops there.
typedef bool (*oa_max_event_callback)(void* context, int kind, bool shift, bool escape, long window, double x,
                                      double y);

static id g_monitor;

/// Calls `callback` with each such event of the app's windows, on the main thread, until the app quits.
void oa_max_watch_events(oa_max_event_callback callback, void* context) {
  if (g_monitor) {
    return;
  }
  NSEventMask mask =
      NSEventMaskFlagsChanged | NSEventMaskKeyDown | NSEventMaskScrollWheel | NSEventMaskLeftMouseDown;
  g_monitor = [NSEvent addLocalMonitorForEventsMatchingMask:mask
                                                    handler:^NSEvent*(NSEvent* event) {
                                                      int kind = 0;
                                                      switch (event.type) {
                                                        case NSEventTypeKeyDown:
                                                          kind = 1;
                                                          break;
                                                        case NSEventTypeScrollWheel:
                                                          kind = 2;
                                                          break;
                                                        case NSEventTypeLeftMouseDown:
                                                          kind = 3;
                                                          break;
                                                        default:
                                                          kind = 0;
                                                      }
                                                      NSWindow* window = event.window;
                                                      NSPoint point = event.locationInWindow;
                                                      CGFloat height = window.contentView.bounds.size.height;
                                                      bool shift = (event.modifierFlags & NSEventModifierFlagShift) != 0;
                                                      bool escape = kind == 1 && event.keyCode == 53;
                                                      bool stop = callback(context, kind, shift, escape,
                                                                           (long)window.windowNumber, point.x,
                                                                           height - point.y);
                                                      return stop ? nil : event;
                                                    }];
}

/// Whether Shift is held now.
bool oa_max_shift_down(void) {
  return (NSEvent.modifierFlags & NSEventModifierFlagShift) != 0;
}
