// The parity run's own screens (docs/gpui-parity.md): a virtual display per lane that no one looks at, where the lane's
// windows, popovers, panels and menus open, so nothing of theirs shows on the person's screens.
//
//   display COPY_PATH...
//
// Makes a display for each COPY_PATH and prints `display INDEX ID X Y WIDTH HEIGHT` for each once all are up, in global
// points, then watches until its standard input closes (the run ends) or it is stopped, and the displays go with it.
// One process makes them all: a display that comes or goes sets the others back to where macOS remembers them. They
// touch the person's displays at one corner only, below and beside the lowest one, and each other the same way, so the
// pointer does not wander onto them. While it runs it watches the windows of every app whose path starts with a
// COPY_PATH (the lane's copies, and web apps made from them):
//   - a window on another display is moved onto the lane's, and reported `moved INDEX PID WINDOW LAYER X Y W H`;
//   - such an app coming to the front is reported `front INDEX PID` and the app that was in front before gets it back.
// A display that moved is reported `origin INDEX X Y`.
// Uses CoreGraphics' CGVirtualDisplay classes, which are private, and `_AXUIElementGetWindow`.

#import <AppKit/AppKit.h>
#import <ApplicationServices/ApplicationServices.h>
#import <CoreGraphics/CoreGraphics.h>
#import <Foundation/Foundation.h>
#include <errno.h>
#include <fcntl.h>
#include <libproc.h>

@interface CGVirtualDisplayDescriptor : NSObject
@property(retain, nonatomic) dispatch_queue_t queue;
@property(copy, nonatomic) NSString* name;
@property(nonatomic) unsigned int maxPixelsHigh;
@property(nonatomic) unsigned int maxPixelsWide;
@property(nonatomic) CGSize sizeInMillimeters;
@property(nonatomic) unsigned int productID;
@property(nonatomic) unsigned int vendorID;
@property(nonatomic) unsigned int serialNum;
@end

@interface CGVirtualDisplayMode : NSObject
- (instancetype)initWithWidth:(unsigned int)width height:(unsigned int)height refreshRate:(double)rate;
@end

@interface CGVirtualDisplaySettings : NSObject
@property(nonatomic) unsigned int hiDPI;
@property(retain, nonatomic) NSArray* modes;
@end

@interface CGVirtualDisplay : NSObject
- (instancetype)initWithDescriptor:(CGVirtualDisplayDescriptor*)descriptor;
- (BOOL)applySettings:(CGVirtualDisplaySettings*)settings;
@property(readonly, nonatomic) CGDirectDisplayID displayID;
@end

extern AXError _AXUIElementGetWindow(AXUIElementRef element, CGWindowID* window);

enum { kMostLanes = 16 };
static const unsigned kWidth = 1600, kHeight = 1000;
static NSString* paths[kMostLanes];
static CGDirectDisplayID displays[kMostLanes];
static int laneCount;
static pid_t personFront;

// ColorSync keeps a profile for each serial even after the display disappears. Reuse the lowest free
// serial across checkouts. The kernel releases the lock when the helper exits, including on a crash.
static unsigned int reserveDisplaySerial(void) {
  NSString* caches = NSSearchPathForDirectoriesInDomains(NSCachesDirectory, NSUserDomainMask, YES).firstObject;
  const int flags = O_CREAT | O_EXLOCK | O_NONBLOCK | O_CLOEXEC | O_NOFOLLOW | O_RDWR;
  for (unsigned int slot = 1; slot <= 16; slot++) {
    NSString* name = [NSString stringWithFormat:@"OpenArcVirtualDisplay-%u.lock", slot];
    NSString* path = [caches stringByAppendingPathComponent:name];
    // Keep the descriptor open for the lifetime of this process, which owns exactly one display.
    if (open(path.fileSystemRepresentation, flags, 0600) >= 0) {
      return 0x0A7C0000 + slot;
    }
    if (errno != EWOULDBLOCK) {
      perror("cannot reserve virtual display");
      return 0;
    }
  }
  fprintf(stderr, "all virtual display serials are in use\n");
  return 0;
}

/// The lane the process belongs to by the path it was started from, or -1.
static int laneOf(pid_t pid) {
  char path[PROC_PIDPATHINFO_MAXSIZE];
  if (proc_pidpath(pid, path, sizeof(path)) <= 0) {
    return -1;
  }
  for (int lane = 0; lane < laneCount; lane++) {
    if ([@(path) hasPrefix:paths[lane]]) {
      return lane;
    }
  }
  return -1;
}

/// Moves the app's window with this number to its lane's display, near the top left corner, keeping its size.
static void moveToOwnDisplay(pid_t pid, CGWindowID number, CGDirectDisplayID own) {
  AXUIElementRef app = AXUIElementCreateApplication(pid);
  CFArrayRef windows = NULL;
  if (AXUIElementCopyAttributeValue(app, kAXWindowsAttribute, (CFTypeRef*)&windows) == kAXErrorSuccess && windows) {
    CGRect bounds = CGDisplayBounds(own);
    for (CFIndex index = 0; index < CFArrayGetCount(windows); index++) {
      AXUIElementRef window = (AXUIElementRef)CFArrayGetValueAtIndex(windows, index);
      CGWindowID found = 0;
      if (_AXUIElementGetWindow(window, &found) == kAXErrorSuccess && found == number) {
        CGPoint origin = CGPointMake(bounds.origin.x + 40, bounds.origin.y + 40);
        AXValueRef value = AXValueCreate(kAXValueCGPointType, &origin);
        AXUIElementSetAttributeValue(window, kAXPositionAttribute, value);
        CFRelease(value);
      }
    }
    CFRelease(windows);
  }
  CFRelease(app);
}

static void watch(void) {
  NSArray* windows = CFBridgingRelease(
      CGWindowListCopyWindowInfo(kCGWindowListOptionOnScreenOnly | kCGWindowListExcludeDesktopElements, kCGNullWindowID));
  for (NSDictionary* info in windows) {
    pid_t pid = [info[(id)kCGWindowOwnerPID] intValue];
    int lane = laneOf(pid);
    if (lane < 0) {
      continue;
    }
    CGDirectDisplayID own = displays[lane];
    CGRect frame;
    if (!CGRectMakeWithDictionaryRepresentation((CFDictionaryRef)info[(id)kCGWindowBounds], &frame) ||
        frame.size.width < 2 || frame.size.height < 2) {
      continue;
    }
    // Any part on another display: the person's. Windows kept off every display (the engine's host) stay.
    BOOL shown = NO;
    uint32_t count = 0;
    CGDirectDisplayID active[32];
    CGGetActiveDisplayList(32, active, &count);
    for (uint32_t index = 0; index < count; index++) {
      if (active[index] != own && CGRectIntersectsRect(CGDisplayBounds(active[index]), frame)) {
        shown = YES;
      }
    }
    if (!shown) {
      continue;
    }
    CGWindowID number = [info[(id)kCGWindowNumber] unsignedIntValue];
    int layer = [info[(id)kCGWindowLayer] intValue];
    moveToOwnDisplay(pid, number, own);
    printf("moved %d %d %u %d %.0f %.0f %.0f %.0f\n", lane, pid, number, layer, frame.origin.x, frame.origin.y,
           frame.size.width, frame.size.height);
    fflush(stdout);
  }
  NSRunningApplication* front = NSWorkspace.sharedWorkspace.frontmostApplication;
  // OPENARC_PARITY_ALLOW_FRONT=1: the run brings the copies forward itself and they stay there.
  const char* allowFront = getenv("OPENARC_PARITY_ALLOW_FRONT");
  BOOL frontAllowed = allowFront && strcmp(allowFront, "1") == 0;
  int lane = front ? laneOf(front.processIdentifier) : -1;
  if (lane >= 0 && frontAllowed) {
    return;
  }
  if (lane >= 0) {
    printf("front %d %d\n", lane, front.processIdentifier);
    fflush(stdout);
    NSRunningApplication* person = [NSRunningApplication runningApplicationWithProcessIdentifier:personFront];
    [person activateWithOptions:0];
  } else if (front) {
    personFront = front.processIdentifier;
  }
}

static CGVirtualDisplay* makeDisplay(int lane) {
  CGVirtualDisplayDescriptor* descriptor = [[CGVirtualDisplayDescriptor alloc] init];
  descriptor.queue = dispatch_get_main_queue();
  descriptor.name = laneCount > 1 ? [NSString stringWithFormat:@"OpenArc Parity %d", lane + 1] : @"OpenArc Parity";
  descriptor.maxPixelsWide = kWidth * 2;
  descriptor.maxPixelsHigh = kHeight * 2;
  descriptor.sizeInMillimeters = CGSizeMake(kWidth * 25.4 / 110, kHeight * 25.4 / 110);
  descriptor.productID = 0x0A7C;
  descriptor.vendorID = 0x0A7C;
  descriptor.serialNum = reserveDisplaySerial();
  if (!descriptor.serialNum) {
    return nil;
  }
  CGVirtualDisplay* display = [[CGVirtualDisplay alloc] initWithDescriptor:descriptor];
  if (!display) {
    fprintf(stderr, "no virtual display\n");
    return nil;
  }
  CGVirtualDisplaySettings* settings = [[CGVirtualDisplaySettings alloc] init];
  // Twice as many pixels as points, as the person's displays have, so captures match.
  settings.hiDPI = 1;
  settings.modes = @[ [[CGVirtualDisplayMode alloc] initWithWidth:kWidth height:kHeight refreshRate:60] ];
  if (![display applySettings:settings]) {
    fprintf(stderr, "the virtual display refused its mode\n");
    return nil;
  }
  displays[lane] = display.displayID;
  return display;
}

static BOOL isOwn(CGDirectDisplayID display) {
  for (int lane = 0; lane < laneCount; lane++) {
    if (displays[lane] == display) {
      return YES;
    }
  }
  return NO;
}

int main(int argc, const char* argv[]) {
  @autoreleasepool {
    if (argc < 2 || argc > kMostLanes + 1) {
      fprintf(stderr, "usage: display COPY_PATH...\n");
      return 2;
    }
    laneCount = argc - 1;
    NSMutableArray* made = [NSMutableArray array];
    for (int lane = 0; lane < laneCount; lane++) {
      paths[lane] = @(argv[lane + 1]);
      CGVirtualDisplay* display = makeDisplay(lane);
      if (!display) {
        return 1;
      }
      [made addObject:display];
    }
    [NSRunLoop.mainRunLoop runUntilDate:[NSDate dateWithTimeIntervalSinceNow:1.5]];
    // One corner touches the person's displays: below and beside the lowest, rightmost one.
    uint32_t count = 0;
    CGDirectDisplayID active[32];
    CGGetActiveDisplayList(32, active, &count);
    double right = 0, bottom = 0;
    for (uint32_t index = 0; index < count; index++) {
      if (isOwn(active[index])) {
        continue;
      }
      CGRect bounds = CGDisplayBounds(active[index]);
      if (CGRectGetMaxY(bounds) > bottom || (CGRectGetMaxY(bounds) == bottom && CGRectGetMaxX(bounds) > right)) {
        bottom = CGRectGetMaxY(bounds);
        right = CGRectGetMaxX(bounds);
      }
    }
    CGDisplayConfigRef config;
    CGBeginDisplayConfiguration(&config);
    for (int lane = 0; lane < laneCount; lane++) {
      CGConfigureDisplayOrigin(config, displays[lane], (int32_t)right + lane * (int32_t)kWidth,
                               (int32_t)bottom + lane * (int32_t)kHeight);
    }
    CGCompleteDisplayConfiguration(config, kCGConfigureForAppOnly);
    [NSRunLoop.mainRunLoop runUntilDate:[NSDate dateWithTimeIntervalSinceNow:1.0]];
    NSMutableArray<NSValue*>* origins = [NSMutableArray array];
    for (int lane = 0; lane < laneCount; lane++) {
      CGRect bounds = CGDisplayBounds(displays[lane]);
      [origins addObject:[NSValue valueWithPoint:NSPointFromCGPoint(bounds.origin)]];
      printf("display %d %u %.0f %.0f %.0f %.0f\n", lane, displays[lane], bounds.origin.x, bounds.origin.y,
             bounds.size.width, bounds.size.height);
    }
    fflush(stdout);
    personFront = NSWorkspace.sharedWorkspace.frontmostApplication.processIdentifier;
    // Ends with the run: its standard input closes.
    [[NSFileHandle fileHandleWithStandardInput] readInBackgroundAndNotify];
    [NSNotificationCenter.defaultCenter addObserverForName:NSFileHandleReadCompletionNotification
                                                    object:nil
                                                     queue:NSOperationQueue.mainQueue
                                                usingBlock:^(NSNotification* note) {
                                                  NSData* data = note.userInfo[NSFileHandleNotificationDataItem];
                                                  if (data.length == 0) {
                                                    exit(0);
                                                  }
                                                  [note.object readInBackgroundAndNotify];
                                                }];
    [NSTimer scheduledTimerWithTimeInterval:0.2
                                    repeats:YES
                                      block:^(NSTimer* timer) {
                                        for (int lane = 0; lane < laneCount; lane++) {
                                          CGRect current = CGDisplayBounds(displays[lane]);
                                          CGPoint last = NSPointToCGPoint(origins[lane].pointValue);
                                          if (!CGRectIsEmpty(current) && !CGPointEqualToPoint(current.origin, last)) {
                                            origins[lane] = [NSValue valueWithPoint:NSPointFromCGPoint(current.origin)];
                                            printf("origin %d %.0f %.0f\n", lane, current.origin.x, current.origin.y);
                                            fflush(stdout);
                                          }
                                        }
                                        watch();
                                      }];
    [NSRunLoop.mainRunLoop run];
    (void)made;
  }
  return 0;
}
