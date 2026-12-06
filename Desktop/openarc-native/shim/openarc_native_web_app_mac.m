// An installed site's own app (docs/gpui-shell.md): what its window asks of the system beyond GPUI.

#import <Cocoa/Cocoa.h>
#import <CoreServices/CoreServices.h>
#import <ImageIO/ImageIO.h>

/// An informational sheet on `view`'s window with one button (a modal alert while another sheet is up).
void oa_native_info_sheet(void* view, const char* title, const char* message, const char* button) {
  NSAlert* alert = [[NSAlert alloc] init];
  alert.alertStyle = NSAlertStyleInformational;
  alert.messageText = [NSString stringWithUTF8String:title];
  alert.informativeText = [NSString stringWithUTF8String:message];
  [alert addButtonWithTitle:[NSString stringWithUTF8String:button]];
  NSWindow* window = ((__bridge NSView*)view).window;
  if (window && !window.attachedSheet) {
    [alert beginSheetModalForWindow:window completionHandler:nil];
  } else {
    [alert runModal];
  }
}

/// The Dock shows the installed app's own icon, at the size of an application icon's canvas.
void oa_native_set_application_icon(const char* bundle_path, double size) {
  @autoreleasepool {
    NSImage* icon = [NSWorkspace.sharedWorkspace iconForFile:[NSString stringWithUTF8String:bundle_path]];
    icon.size = NSMakeSize(size, size);
    NSApp.applicationIconImage = icon;
  }
}

/// Opens `url` with the application at `application_path`, bringing it forward.
void oa_native_open_url_with_application(const char* url, const char* application_path) {
  @autoreleasepool {
    NSURL* address = [NSURL URLWithString:[NSString stringWithUTF8String:url]];
    NSURL* application = [NSURL fileURLWithPath:[NSString stringWithUTF8String:application_path] isDirectory:YES];
    if (!address || !application) {
      return;
    }
    NSWorkspaceOpenConfiguration* configuration = [NSWorkspaceOpenConfiguration configuration];
    configuration.activates = YES;
    [NSWorkspace.sharedWorkspace openURLs:@[ address ]
                     withApplicationAtURL:application
                            configuration:configuration
                        completionHandler:nil];
  }
}

/// Sends the action `selector` to the first responder, as a menu item without a target does.
void oa_native_send_action(const char* selector) {
  [NSApp sendAction:NSSelectorFromString([NSString stringWithUTF8String:selector]) to:nil from:nil];
}

/// Install Current Site as App's question, as the browser window's sheet: a name field under the message, Install and
/// Cancel. `done` gets the typed name, or NULL for Cancel, once.
void oa_native_web_app_install_prompt(void* view,
                                      const char* title,
                                      const char* message,
                                      const char* install,
                                      const char* cancel,
                                      const char* name,
                                      const char* placeholder,
                                      void (*done)(void* context, const char* name),
                                      void* context) {
  NSAlert* alert = [[NSAlert alloc] init];
  alert.alertStyle = NSAlertStyleInformational;
  alert.messageText = [NSString stringWithUTF8String:title];
  alert.informativeText = [NSString stringWithUTF8String:message];
  [alert addButtonWithTitle:[NSString stringWithUTF8String:install]];
  [alert addButtonWithTitle:[NSString stringWithUTF8String:cancel]];
  NSTextField* field = [NSTextField textFieldWithString:[NSString stringWithUTF8String:name]];
  field.placeholderString = [NSString stringWithUTF8String:placeholder];
  field.frame = NSMakeRect(0, 0, 320, 24);
  [field selectText:nil];
  alert.accessoryView = field;
  void (^finish)(NSModalResponse) = ^(NSModalResponse response) {
    done(context, response == NSAlertFirstButtonReturn ? field.stringValue.UTF8String : NULL);
  };
  NSWindow* window = ((__bridge NSView*)view).window;
  if (window && !window.attachedSheet) {
    [alert beginSheetModalForWindow:window completionHandler:finish];
    [alert.window makeFirstResponder:field];
  } else {
    finish([alert runModal]);
  }
}

/// An app icon's picture from an encoded image (PNG, ICO, JPEG…): 512 points square, the image on white in a rounded
/// square with a soft shadow, as the browser window makes an installed app's icon. `done` gets the PNG bytes, or NULL
/// when the image could not be read, during the call.
void oa_native_web_app_icon_png(const uint8_t* bytes,
                                size_t length,
                                void (*done)(void* context, const uint8_t* png, size_t length),
                                void* context) {
  @autoreleasepool {
    const CGFloat canvas = 512;
    NSData* data = [NSData dataWithBytes:bytes length:length];
    CGImageSourceRef source = CGImageSourceCreateWithData((__bridge CFDataRef)data,
                                                          (__bridge CFDictionaryRef) @{(id)kCGImageSourceShouldCache : @NO});
    CGImageRef image = NULL;
    if (source) {
      NSDictionary* properties = CFBridgingRelease(CGImageSourceCopyPropertiesAtIndex(source, 0, NULL));
      NSInteger width = [properties[(id)kCGImagePropertyPixelWidth] integerValue];
      NSInteger height = [properties[(id)kCGImagePropertyPixelHeight] integerValue];
      if (width > 0 && height > 0) {
        if (MAX(width, height) <= canvas) {
          image = CGImageSourceCreateImageAtIndex(source, 0,
                                                  (__bridge CFDictionaryRef) @{(id)kCGImageSourceShouldCacheImmediately : @YES});
        } else {
          image = CGImageSourceCreateThumbnailAtIndex(source, 0, (__bridge CFDictionaryRef) @{
            (id)kCGImageSourceCreateThumbnailFromImageAlways : @YES,
            (id)kCGImageSourceCreateThumbnailWithTransform : @YES,
            (id)kCGImageSourceShouldCacheImmediately : @YES,
            (id)kCGImageSourceThumbnailMaxPixelSize : @(canvas),
          });
        }
      }
      CFRelease(source);
    }
    if (!image) {
      done(context, NULL, 0);
      return;
    }
    NSBitmapImageRep* bitmap = [[NSBitmapImageRep alloc] initWithBitmapDataPlanes:NULL
                                                                       pixelsWide:(NSInteger)canvas
                                                                       pixelsHigh:(NSInteger)canvas
                                                                    bitsPerSample:8
                                                                  samplesPerPixel:4
                                                                         hasAlpha:YES
                                                                         isPlanar:NO
                                                                   colorSpaceName:NSDeviceRGBColorSpace
                                                                      bytesPerRow:0
                                                                     bitsPerPixel:0];
    NSGraphicsContext* graphics = bitmap ? [NSGraphicsContext graphicsContextWithBitmapImageRep:bitmap] : nil;
    if (!graphics) {
      CGImageRelease(image);
      done(context, NULL, 0);
      return;
    }
    bitmap.size = NSMakeSize(canvas, canvas);
    NSRect canvasRect = NSMakeRect(0, 0, canvas, canvas);
    NSBezierPath* mask = [NSBezierPath bezierPathWithRoundedRect:NSInsetRect(canvasRect, 50, 50) xRadius:92 yRadius:92];
    [NSGraphicsContext saveGraphicsState];
    NSGraphicsContext.currentContext = graphics;
    graphics.shouldAntialias = YES;
    graphics.imageInterpolation = NSImageInterpolationHigh;
    [NSColor.clearColor setFill];
    NSRectFillUsingOperation(canvasRect, NSCompositingOperationCopy);
    [NSGraphicsContext saveGraphicsState];
    NSShadow* shadow = [[NSShadow alloc] init];
    shadow.shadowColor = [NSColor.blackColor colorWithAlphaComponent:77.0 / 255.0];
    shadow.shadowBlurRadius = 5;
    shadow.shadowOffset = NSMakeSize(0, -5);
    [shadow set];
    [NSColor.blackColor setFill];
    [mask fill];
    [NSGraphicsContext restoreGraphicsState];
    [NSGraphicsContext saveGraphicsState];
    [mask addClip];
    [NSColor.whiteColor setFill];
    NSRectFill(canvasRect);
    CGContextSetInterpolationQuality(graphics.CGContext,
                                     CGImageGetWidth(image) == canvas && CGImageGetHeight(image) == canvas
                                         ? kCGInterpolationNone
                                         : kCGInterpolationHigh);
    CGContextDrawImage(graphics.CGContext, NSRectToCGRect(canvasRect), image);
    [NSGraphicsContext restoreGraphicsState];
    [NSGraphicsContext restoreGraphicsState];
    CGImageRelease(image);
    NSData* png = [bitmap representationUsingType:NSBitmapImageFileTypePNG properties:@{}];
    done(context, png.bytes, png.length);
  }
}

/// An installed app's bundle is ready: Finder forgets the icon it cached for the path, Launch Services learns the
/// bundle, and the app opens as a process of its own, coming forward unless `activate` is false.
void oa_native_web_app_installed(const char* bundle_path, bool activate) {
  @autoreleasepool {
    NSString* path = [NSString stringWithUTF8String:bundle_path];
    NSURL* bundle = [NSURL fileURLWithPath:path isDirectory:YES];
    [NSWorkspace.sharedWorkspace setIcon:nil forFile:path options:0];
    LSRegisterURL((__bridge CFURLRef)bundle, true);
    NSWorkspaceOpenConfiguration* configuration = [NSWorkspaceOpenConfiguration configuration];
    configuration.activates = activate;
    configuration.createsNewApplicationInstance = YES;
    [NSWorkspace.sharedWorkspace openApplicationAtURL:bundle configuration:configuration completionHandler:nil];
  }
}
