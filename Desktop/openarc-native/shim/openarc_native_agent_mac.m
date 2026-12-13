// The agent socket's native pieces on macOS: who is on the other end of a connection, the app it runs in, and the
// question the person answers before an agent drives the browser, as the AppKit interface asks it
// (`BrowserAgentCaller`, `BrowserAgentGate`).

#import <AppKit/AppKit.h>
#import "openarc_native_alert_mac.h"
#import <Security/Security.h>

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
/// seconds. An empty `allow_once` leaves that button out, as the question before a sign-in has none. The alert runs from the main queue, outside whatever the caller is doing; it brings the app forward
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
      OAAlert* alert = [[OAAlert alloc] init];
      alert.messageText = message;
      alert.informativeText = information;
      if (path.length) {
        alert.icon = [NSWorkspace.sharedWorkspace iconForFile:path];
      }
      // Return and Escape both refuse access. Keep the caller's indices when Allow Once is absent.
      if (!buttons[2].length) {
        done(context, 2);
        return;
      }
      [alert addCancelButtonWithTitle:buttons[2]];
      NSMutableArray<NSNumber*>* places = [NSMutableArray arrayWithObject:@2];
      for (NSInteger place = 1; place >= 0; --place) {
        if (buttons[place].length) {
          [alert addButtonWithTitle:buttons[place]];
          [places addObject:@(place)];
        }
      }
      NSTimer* timer = [NSTimer timerWithTimeInterval:timeout
                                              repeats:NO
                                                block:^(NSTimer* __unused fired) {
                                                  [NSApp abortModal];
                                                }];
      [NSRunLoop.mainRunLoop addTimer:timer forMode:NSModalPanelRunLoopMode];
      NSModalResponse response = [alert runModal];
      [timer invalidate];
      const NSInteger pressed = response - NSAlertFirstButtonReturn;
      int answer = response == NSModalResponseAbort                       ? 3
                   : pressed >= 0 && pressed < (NSInteger)places.count ? places[pressed].intValue
                                                                         : 2;
      done(context, answer);
    }
  });
}

/// The accounts of the login keychain's internet passwords whose server starts with `prefix`: a line each, the server
/// and the account split by a tab. Attributes only: no password is read, so nothing asks the person.
char* oa_agent_keychain_accounts(const char* prefix) {
  @autoreleasepool {
    NSString* start = OpenArcAgentString(prefix) ?: @"";
    NSDictionary* query = @{
      (__bridge id)kSecClass : (__bridge id)kSecClassInternetPassword,
      (__bridge id)kSecMatchLimit : (__bridge id)kSecMatchLimitAll,
      (__bridge id)kSecReturnAttributes : @YES,
    };
    CFTypeRef result = NULL;
    NSMutableArray<NSString*>* lines = [NSMutableArray array];
    if (SecItemCopyMatching((__bridge CFDictionaryRef)query, &result) == errSecSuccess) {
      NSArray<NSDictionary*>* items = CFBridgingRelease(result);
      for (NSDictionary* item in items) {
        NSString* server = item[(__bridge id)kSecAttrServer];
        NSString* account = item[(__bridge id)kSecAttrAccount];
        if ([server isKindOfClass:NSString.class] && [server hasPrefix:start] && [account isKindOfClass:NSString.class]) {
          [lines addObject:[NSString stringWithFormat:@"%@\t%@", server, account]];
        }
      }
    }
    return strdup([lines componentsJoinedByString:@"\n"].UTF8String ?: "");
  }
}

/// Fetches `url` with the cookie, user agent and referrer given (each may be empty), without the system's own
/// cookies, and writes the body to `destination`. Answers a JSON object: `status`, `bytes`, `file` (the name the
/// answer suggests), `contentType`, or `error`. Call it off the main thread: it waits for the answer.
char* oa_agent_download(const char* url,
                        const char* cookie,
                        const char* user_agent,
                        const char* referer,
                        const char* destination) {
  @autoreleasepool {
    NSURL* address = [NSURL URLWithString:OpenArcAgentString(url) ?: @""];
    NSMutableDictionary* answer = [NSMutableDictionary dictionary];
    if (address == nil) {
      answer[@"error"] = @"That is not an address.";
    } else {
      NSMutableURLRequest* request = [NSMutableURLRequest requestWithURL:address];
      request.HTTPShouldHandleCookies = NO;
      NSDictionary<NSString*, NSString*>* headers = @{
        @"Cookie" : OpenArcAgentString(cookie) ?: @"",
        @"User-Agent" : OpenArcAgentString(user_agent) ?: @"",
        @"Referer" : OpenArcAgentString(referer) ?: @"",
      };
      [headers enumerateKeysAndObjectsUsingBlock:^(NSString* name, NSString* value, BOOL* __unused stop) {
        if (value.length) {
          [request setValue:value forHTTPHeaderField:name];
        }
      }];
      NSURLSessionConfiguration* configuration = NSURLSessionConfiguration.ephemeralSessionConfiguration;
      configuration.HTTPCookieStorage = nil;
      NSURLSession* session = [NSURLSession sessionWithConfiguration:configuration];
      dispatch_semaphore_t finished = dispatch_semaphore_create(0);
      __block NSData* body = nil;
      __block NSURLResponse* response = nil;
      __block NSError* failure = nil;
      [[session dataTaskWithRequest:request
                  completionHandler:^(NSData* data, NSURLResponse* answered, NSError* error) {
                    body = data;
                    response = answered;
                    failure = error;
                    dispatch_semaphore_signal(finished);
                  }] resume];
      dispatch_semaphore_wait(finished, DISPATCH_TIME_FOREVER);
      [session finishTasksAndInvalidate];
      NSString* target = OpenArcAgentString(destination) ?: @"";
      if (failure != nil) {
        answer[@"error"] = failure.localizedDescription ?: @"The download failed.";
      } else if (![body ?: [NSData data] writeToFile:target options:NSDataWritingAtomic error:&failure]) {
        answer[@"error"] = failure.localizedDescription ?: @"The file could not be written.";
      } else {
        NSHTTPURLResponse* http = [response isKindOfClass:NSHTTPURLResponse.class] ? (NSHTTPURLResponse*)response : nil;
        answer[@"status"] = @(http.statusCode);
        answer[@"bytes"] = @(body.length);
        answer[@"file"] = response.suggestedFilename ?: address.lastPathComponent ?: @"";
        NSString* type = [http valueForHTTPHeaderField:@"Content-Type"];
        if (type.length) {
          answer[@"contentType"] = type;
        }
      }
    }
    NSData* json = [NSJSONSerialization dataWithJSONObject:answer options:0 error:nil];
    NSString* text = json ? [[NSString alloc] initWithData:json encoding:NSUTF8StringEncoding] : @"{}";
    return strdup(text.UTF8String ?: "{}");
  }
}
