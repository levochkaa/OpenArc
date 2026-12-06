// An installed site's own app (docs/gpui-shell.md): what its window asks of the system beyond GPUI.

#import <Cocoa/Cocoa.h>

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
