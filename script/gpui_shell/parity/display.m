// The parity run's own screen (docs/gpui-parity.md): a virtual display no one looks at, where both copies' windows,
// popovers, panels and menus open, so nothing of theirs shows on the person's screens.
//
//   display WORK_DIR [WIDTH HEIGHT]
//
// Prints `display ID X Y WIDTH HEIGHT` once the display is up, in global points, then watches until its standard input
// closes (the run ends) or it is stopped, and the display goes with it. It touches the person's displays at one corner
// only, below and beside the lowest one, so the pointer does not wander onto it. While it runs it watches the windows
// of every app started from WORK_DIR (the copies, and web apps made from them):
//   - a window on another display is moved onto this one, and reported `moved PID WINDOW LAYER X Y W H`;
//   - such an app coming to the front is reported `front PID` and the app that was in front before gets it back.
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

static NSString* work;
static CGDirectDisplayID own;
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

/// Whether the process was started from the run's folder.
static BOOL isCopy(pid_t pid) {
  char path[PROC_PIDPATHINFO_MAXSIZE];
  if (proc_pidpath(pid, path, sizeof(path)) <= 0) {
    return NO;
  }
  return [@(path) hasPrefix:work];
}

/// Moves the app's window with this number to the display's top left corner, keeping its size.
static void moveToOwnDisplay(pid_t pid, CGWindowID number) {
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
    if (!isCopy(pid)) {
      continue;
    }
    CGRect frame;
    if (!CGRectMakeWithDictionaryRepresentation((CFDictionaryRef)info[(id)kCGWindowBounds], &frame) ||
        frame.size.width < 2 || frame.size.height < 2) {
      continue;
    }
    // Any part on another display: the person's. Windows kept off every display (the engine's host) stay.
    BOOL shown = NO;
    uint32_t count = 0;
    CGDirectDisplayID displays[16];
    CGGetActiveDisplayList(16, displays, &count);
    for (uint32_t index = 0; index < count; index++) {
      if (displays[index] != own && CGRectIntersectsRect(CGDisplayBounds(displays[index]), frame)) {
        shown = YES;
      }
    }
    if (!shown) {
      continue;
    }
    CGWindowID number = [info[(id)kCGWindowNumber] unsignedIntValue];
    int layer = [info[(id)kCGWindowLayer] intValue];
    moveToOwnDisplay(pid, number);
    printf("moved %d %u %d %.0f %.0f %.0f %.0f\n", pid, number, layer, frame.origin.x, frame.origin.y,
           frame.size.width, frame.size.height);
    fflush(stdout);
  }
  NSRunningApplication* front = NSWorkspace.sharedWorkspace.frontmostApplication;
  // OPENARC_PARITY_ALLOW_FRONT=1: the run brings the copies forward itself and they stay there.
  const char* allowFront = getenv("OPENARC_PARITY_ALLOW_FRONT");
  BOOL frontAllowed = allowFront && strcmp(allowFront, "1") == 0;
  if (front && isCopy(front.processIdentifier) && frontAllowed) {
    return;
  }
  if (front && isCopy(front.processIdentifier)) {
    printf("front %d\n", front.processIdentifier);
    fflush(stdout);
    NSRunningApplication* person = [NSRunningApplication runningApplicationWithProcessIdentifier:personFront];
    [person activateWithOptions:0];
  } else if (front) {
    personFront = front.processIdentifier;
  }
}

int main(int argc, const char* argv[]) {
  @autoreleasepool {
    if (argc < 2) {
      fprintf(stderr, "usage: display WORK_DIR [WIDTH HEIGHT]\n");
      return 2;
    }
    work = @(argv[1]);
    unsigned width = argc > 3 ? (unsigned)atoi(argv[2]) : 1600;
    unsigned height = argc > 3 ? (unsigned)atoi(argv[3]) : 1000;
    CGVirtualDisplayDescriptor* descriptor = [[CGVirtualDisplayDescriptor alloc] init];
    descriptor.queue = dispatch_get_main_queue();
    descriptor.name = @"OpenArc Parity";
    descriptor.maxPixelsWide = width * 2;
    descriptor.maxPixelsHigh = height * 2;
    descriptor.sizeInMillimeters = CGSizeMake(width * 25.4 / 110, height * 25.4 / 110);
    descriptor.productID = 0x0A7C;
    descriptor.vendorID = 0x0A7C;
    descriptor.serialNum = reserveDisplaySerial();
    if (!descriptor.serialNum) {
      return 1;
    }
    CGVirtualDisplay* display = [[CGVirtualDisplay alloc] initWithDescriptor:descriptor];
    if (!display) {
      fprintf(stderr, "no virtual display\n");
      return 1;
    }
    CGVirtualDisplaySettings* settings = [[CGVirtualDisplaySettings alloc] init];
    // Twice as many pixels as points, as the person's displays have, so captures match.
    settings.hiDPI = 1;
    settings.modes = @[ [[CGVirtualDisplayMode alloc] initWithWidth:width height:height refreshRate:60] ];
    if (![display applySettings:settings]) {
      fprintf(stderr, "the virtual display refused its mode\n");
      return 1;
    }
    own = display.displayID;
    [NSRunLoop.mainRunLoop runUntilDate:[NSDate dateWithTimeIntervalSinceNow:1.5]];
    // One corner touches the person's displays: below and beside the lowest, rightmost one.
    uint32_t count = 0;
    CGDirectDisplayID displays[16];
    CGGetActiveDisplayList(16, displays, &count);
    double right = 0, bottom = 0;
    for (uint32_t index = 0; index < count; index++) {
      if (displays[index] == own) {
        continue;
      }
      CGRect bounds = CGDisplayBounds(displays[index]);
      if (CGRectGetMaxY(bounds) > bottom || (CGRectGetMaxY(bounds) == bottom && CGRectGetMaxX(bounds) > right)) {
        bottom = CGRectGetMaxY(bounds);
        right = CGRectGetMaxX(bounds);
      }
    }
    CGDisplayConfigRef config;
    CGBeginDisplayConfiguration(&config);
    CGConfigureDisplayOrigin(config, own, (int32_t)right, (int32_t)bottom);
    CGCompleteDisplayConfiguration(config, kCGConfigureForAppOnly);
    [NSRunLoop.mainRunLoop runUntilDate:[NSDate dateWithTimeIntervalSinceNow:1.0]];
    CGRect bounds = CGDisplayBounds(own);
    printf("display %u %.0f %.0f %.0f %.0f\n", own, bounds.origin.x, bounds.origin.y, bounds.size.width,
           bounds.size.height);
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
    __block CGPoint lastOrigin = bounds.origin;
    [NSTimer scheduledTimerWithTimeInterval:0.2
                                    repeats:YES
                                      block:^(NSTimer* timer) {
                                        CGRect current = CGDisplayBounds(own);
                                        if (!CGRectIsEmpty(current) && !CGPointEqualToPoint(current.origin, lastOrigin)) {
                                          lastOrigin = current.origin;
                                          printf("origin %.0f %.0f\n", lastOrigin.x, lastOrigin.y);
                                          fflush(stdout);
                                        }
                                        watch();
                                      }];
    [NSRunLoop.mainRunLoop run];
  }
  return 0;
}
