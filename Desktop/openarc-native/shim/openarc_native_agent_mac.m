// The agent socket's native pieces on macOS: who is on the other end of a connection, the app it runs in, and the
// question the person answers before an agent drives the browser, as the AppKit interface asks it
// (`BrowserAgentCaller`, `BrowserAgentGate`).

#import <AppKit/AppKit.h>

#include <libproc.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/sysctl.h>
#include <sys/un.h>

static NSString* OpenArcAgentString(const char* value) {
  return value ? [NSString stringWithUTF8String:value] : nil;
}

/// The process on the other end of a connected Unix socket, or 0.
int oa_agent_peer_pid(int socket) {
  pid_t pid = 0;
  socklen_t size = sizeof(pid);
  return getsockopt(socket, SOL_LOCAL, LOCAL_PEERPID, &pid, &size) == 0 ? pid : 0;
}

/// Keeps a write to a client that went away from raising SIGPIPE, which would end the app.
void oa_agent_no_sigpipe(int socket) {
  int on = 1;
  setsockopt(socket, SOL_SOCKET, SO_NOSIGPIPE, &on, sizeof(on));
}

/// Sets the file mode mask, returning the one before, so a socket's path is only this user's from its first moment.
unsigned oa_agent_umask(unsigned mask) {
  return umask((mode_t)mask);
}

/// The executables from `pid` outward to the first process without a parent, a line each.
char* oa_agent_process_chain(int pid) {
  NSMutableArray<NSString*>* paths = [NSMutableArray array];
  pid_t current = pid;
  // A chain longer than this is a loop or not worth naming.
  for (int step = 0; step < 24 && current > 1; step++) {
    char path[PROC_PIDPATHINFO_MAXSIZE];
    if (proc_pidpath(current, path, sizeof(path)) > 0) {
      [paths addObject:[NSString stringWithUTF8String:path]];
    }
    struct kinfo_proc info;
    size_t size = sizeof(info);
    int name[4] = {CTL_KERN, KERN_PROC, KERN_PROC_PID, current};
    if (sysctl(name, 4, &info, &size, NULL, 0) != 0 || size == 0) {
      break;
    }
    pid_t parent = info.kp_eproc.e_ppid;
    if (parent == current) {
      break;
    }
    current = parent;
  }
  return strdup([paths componentsJoinedByString:@"\n"].UTF8String ?: "");
}

/// The bundle identifier of the app at `path`, or NULL.
char* oa_agent_bundle_identifier(const char* path) {
  @autoreleasepool {
    NSString* identifier = [NSBundle bundleWithPath:OpenArcAgentString(path)].bundleIdentifier;
    return identifier.length ? strdup(identifier.UTF8String) : NULL;
  }
}

/// The name the app at `path` shows under, as Finder names it, without ".app".
char* oa_agent_app_name(const char* path) {
  @autoreleasepool {
    NSString* name = [NSFileManager.defaultManager displayNameAtPath:OpenArcAgentString(path)];
    name = [name stringByReplacingOccurrencesOfString:@".app" withString:@""];
    return name.length ? strdup(name.UTF8String) : NULL;
  }
}

/// The icon of the app at `path`, `points` a side, as PNG.
uint8_t* oa_agent_app_icon_png(const char* path, double points, double scale, size_t* length) {
  @autoreleasepool {
    NSImage* image = [NSWorkspace.sharedWorkspace iconForFile:OpenArcAgentString(path)];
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
    bitmap = [bitmap bitmapImageRepByRetaggingWithColorSpace:NSColorSpace.sRGBColorSpace];
    [NSGraphicsContext saveGraphicsState];
    NSGraphicsContext.currentContext = [NSGraphicsContext graphicsContextWithBitmapImageRep:bitmap];
    NSGraphicsContext.currentContext.imageInterpolation = NSImageInterpolationHigh;
    [image drawInRect:NSMakeRect(0, 0, points, points)
             fromRect:NSZeroRect
            operation:NSCompositingOperationSourceOver
             fraction:1];
    [NSGraphicsContext restoreGraphicsState];
    NSData* data = [bitmap representationUsingType:NSBitmapImageFileTypePNG properties:@{}];
    if (!data.length) {
      return NULL;
    }
    uint8_t* bytes = malloc(data.length);
    memcpy(bytes, data.bytes, data.length);
    *length = data.length;
    return bytes;
  }
}

/// Asks the person whether an agent may drive the browser, in an alert over every app as the AppKit interface asks:
/// `done` gets 0 for Allow, 1 for Allow Once, 2 for Don't Allow and 3 when nobody answered within `timeout`
/// seconds. The alert runs from the main queue, outside whatever the caller is doing; it brings the app forward
/// only when `activate` is set.
void oa_agent_ask(const char* title,
                  const char* detail,
                  const char* app_path,
                  const char* allow,
                  const char* allow_once,
                  const char* deny,
                  double timeout,
                  bool activate,
                  void (*done)(void*, int),
                  void* context) {
  NSString* message = OpenArcAgentString(title) ?: @"";
  NSString* information = OpenArcAgentString(detail) ?: @"";
  NSString* path = OpenArcAgentString(app_path);
  NSArray<NSString*>* buttons =
      @[ OpenArcAgentString(allow) ?: @"", OpenArcAgentString(allow_once) ?: @"", OpenArcAgentString(deny) ?: @"" ];
  dispatch_async(dispatch_get_main_queue(), ^{
    @autoreleasepool {
      if (activate) {
        [NSApp activateIgnoringOtherApps:YES];
      }
      NSAlert* alert = [[NSAlert alloc] init];
      alert.messageText = message;
      alert.informativeText = information;
      if (path.length) {
        alert.icon = [NSWorkspace.sharedWorkspace iconForFile:path];
      }
      for (NSString* button in buttons) {
        [alert addButtonWithTitle:button];
      }
      alert.buttons.lastObject.keyEquivalent = @"\e";
      NSTimer* timer = [NSTimer timerWithTimeInterval:timeout
                                              repeats:NO
                                                block:^(NSTimer* __unused fired) {
                                                  [NSApp abortModal];
                                                }];
      [NSRunLoop.mainRunLoop addTimer:timer forMode:NSModalPanelRunLoopMode];
      NSModalResponse response = [alert runModal];
      [timer invalidate];
      int answer = response == NSAlertFirstButtonReturn    ? 0
                   : response == NSAlertSecondButtonReturn ? 1
                   : response == NSModalResponseAbort      ? 3
                                                           : 2;
      done(context, answer);
    }
  });
}
