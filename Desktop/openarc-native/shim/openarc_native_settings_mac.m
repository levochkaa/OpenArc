// What the shell's Settings, About and welcome windows need from macOS: the app's defaults beyond flags, the app's
// pictures (its icon choices, other browsers' icons), the default browser, folders to choose and files to show.

#import <Cocoa/Cocoa.h>
#import "openarc_native_alert_mac.h"
#import <Security/Security.h>
#import <ServiceManagement/ServiceManagement.h>
#import <UniformTypeIdentifiers/UniformTypeIdentifiers.h>

static NSString* OpenArcString(const char* value) {
  return value ? [NSString stringWithUTF8String:value] : nil;
}

static uint8_t* OpenArcPNG(NSImage* image, double points, double scale, size_t* length) {
  if (!image) {
    return NULL;
  }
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
  // GPUI takes a PNG's values as sRGB.
  bitmap = [bitmap bitmapImageRepByRetaggingWithColorSpace:NSColorSpace.sRGBColorSpace];
  [NSGraphicsContext saveGraphicsState];
  NSGraphicsContext.currentContext = [NSGraphicsContext graphicsContextWithBitmapImageRep:bitmap];
  NSGraphicsContext.currentContext.imageInterpolation = NSImageInterpolationHigh;
  [image drawInRect:NSMakeRect(0, 0, points, points)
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
  *length = png.length;
  return bytes;
}

/// Whether the app's defaults hold anything under `key`.
bool oa_settings_has(const char* key) {
  @autoreleasepool {
    return [NSUserDefaults.standardUserDefaults objectForKey:OpenArcString(key)] != nil;
  }
}

/// The number the app's defaults hold under `key`, or `fallback`.
double oa_settings_double(const char* key, double fallback) {
  @autoreleasepool {
    id value = [NSUserDefaults.standardUserDefaults objectForKey:OpenArcString(key)];
    return [value isKindOfClass:NSNumber.class] ? [value doubleValue] : fallback;
  }
}

void oa_settings_set_double(const char* key, double value) {
  @autoreleasepool {
    [NSUserDefaults.standardUserDefaults setDouble:value forKey:OpenArcString(key)];
  }
}

/// Stores the string under `key`; NULL removes the key.
void oa_settings_set_string(const char* key, const char* value) {
  @autoreleasepool {
    if (value) {
      [NSUserDefaults.standardUserDefaults setObject:OpenArcString(value) forKey:OpenArcString(key)];
    } else {
      [NSUserDefaults.standardUserDefaults removeObjectForKey:OpenArcString(key)];
    }
  }
}

/// The dictionary of strings under `key` (`browser.settings.siteEngines`) as "key\tvalue" lines, strdup'd for the
/// caller; NULL when the key holds none.
char* oa_settings_string_map(const char* key) {
  @autoreleasepool {
    NSDictionary* map = [NSUserDefaults.standardUserDefaults dictionaryForKey:OpenArcString(key)];
    if (!map) {
      return NULL;
    }
    NSMutableString* lines = [NSMutableString string];
    for (id name in map) {
      id value = map[name];
      if ([name isKindOfClass:NSString.class] && [value isKindOfClass:NSString.class]) {
        [lines appendFormat:@"%@\t%@\n", name, value];
      }
    }
    return strdup(lines.UTF8String);
  }
}

/// Stores "key\tvalue" lines as a dictionary of strings under `key`; no lines remove the key.
void oa_settings_set_string_map(const char* key, const char* lines) {
  @autoreleasepool {
    NSMutableDictionary* map = [NSMutableDictionary dictionary];
    for (NSString* line in [OpenArcString(lines) componentsSeparatedByString:@"\n"]) {
      NSRange tab = [line rangeOfString:@"\t"];
      if (tab.location != NSNotFound) {
        map[[line substringToIndex:tab.location]] = [line substringFromIndex:NSMaxRange(tab)];
      }
    }
    if (map.count) {
      [NSUserDefaults.standardUserDefaults setObject:map forKey:OpenArcString(key)];
    } else {
      [NSUserDefaults.standardUserDefaults removeObjectForKey:OpenArcString(key)];
    }
  }
}

/// A picture of the app's asset catalog (an app icon choice, a provider's logo), `points` a side: PNG bytes the caller
/// frees with `oa_native_free`, or NULL when the app has no such picture.
uint8_t* oa_settings_image_png(const char* name, double points, double scale, size_t* length) {
  @autoreleasepool {
    return OpenArcPNG([NSImage imageNamed:OpenArcString(name)], points, scale, length);
  }
}

/// The icon of the first installed app of these bundle identifiers (a line each), or NULL when none is installed.
uint8_t* oa_settings_app_icon_png(const char* bundle_identifiers, double points, double scale, size_t* length) {
  @autoreleasepool {
    for (NSString* identifier in [OpenArcString(bundle_identifiers) componentsSeparatedByString:@"\n"]) {
      if (!identifier.length) {
        continue;
      }
      NSURL* url = [NSWorkspace.sharedWorkspace URLForApplicationWithBundleIdentifier:identifier];
      if (url) {
        return OpenArcPNG([NSWorkspace.sharedWorkspace iconForFile:url.path], points, scale, length);
      }
    }
    return NULL;
  }
}

/// The running app's own icon.
uint8_t* oa_settings_application_icon_png(double points, double scale, size_t* length) {
  @autoreleasepool {
    return OpenArcPNG(NSApp.applicationIconImage, points, scale, length);
  }
}

/// A value of the app's Info.plist ("CFBundleShortVersionString"), or NULL.
char* oa_settings_info_string(const char* key) {
  @autoreleasepool {
    id value = [NSBundle.mainBundle objectForInfoDictionaryKey:OpenArcString(key)];
    return [value isKindOfClass:NSString.class] && [value length] ? strdup([value UTF8String]) : NULL;
  }
}

/// The running system's version, as `NSProcessInfo.operatingSystemVersion` has it.
void oa_settings_system_version(long* major, long* minor, long* patch) {
  NSOperatingSystemVersion version = NSProcessInfo.processInfo.operatingSystemVersion;
  *major = (long)version.majorVersion;
  *minor = (long)version.minorVersion;
  *patch = (long)version.patchVersion;
}

/// A moment as `Date.formatted(.dateTime.month(.abbreviated).day().hour().minute())` writes it in the locale.
char* oa_settings_date_time(double seconds_since_1970) {
  @autoreleasepool {
    NSDateFormatter* formatter = [[NSDateFormatter alloc] init];
    formatter.locale = NSLocale.autoupdatingCurrentLocale;
    [formatter setLocalizedDateFormatFromTemplate:@"MMMdjmm"];
    NSString* text = [formatter stringFromDate:[NSDate dateWithTimeIntervalSince1970:seconds_since_1970]];
    return text.length ? strdup(text.UTF8String) : NULL;
  }
}

/// Switch Back needs one browser that handled both schemes before the trial.
static NSString* OpenArcWebHandler(void) {
  NSString* identifier = nil;
  for (NSString* scheme in @[ @"http", @"https" ]) {
    NSURL* url = [NSURL URLWithString:[scheme stringByAppendingString:@"://openarc.default-handler-check"]];
    NSURL* handler = [NSWorkspace.sharedWorkspace URLForApplicationToOpenURL:url];
    NSString* current = handler ? [NSBundle bundleWithURL:handler].bundleIdentifier : nil;
    if (!current.length || (identifier && [identifier caseInsensitiveCompare:current] != NSOrderedSame)) {
      return nil;
    }
    identifier = current;
  }
  return identifier;
}

bool oa_settings_is_default_browser(void) {
  @autoreleasepool {
    NSString* handler = OpenArcWebHandler();
    return handler && [handler caseInsensitiveCompare:NSBundle.mainBundle.bundleIdentifier] == NSOrderedSame;
  }
}

/// Whether macOS opens the app at login.
bool oa_settings_opens_at_login(void) {
  @autoreleasepool {
    return SMAppService.mainAppService.status == SMAppServiceStatusEnabled;
  }
}

/// Adds the app to the login items or takes it out. Where the person switched it off in System Settings, only they
/// can switch it on again: its list opens.
bool oa_settings_set_opens_at_login(bool on) {
  @autoreleasepool {
    SMAppService* service = SMAppService.mainAppService;
    NSError* error = nil;
    if (on) {
      const bool added = [service registerAndReturnError:&error];
      if (service.status == SMAppServiceStatusRequiresApproval) {
        [SMAppService openSystemSettingsLoginItems];
        return true;
      }
      if (!added) {
        NSLog(@"cannot open at login: %@", error);
      }
      return added;
    }
    const SMAppServiceStatus status = service.status;
    if (status == SMAppServiceStatusNotRegistered || status == SMAppServiceStatusNotFound) {
      return true;
    }
    const bool removed = [service unregisterAndReturnError:&error];
    if (!removed) {
      NSLog(@"cannot stop opening at login: %@", error);
    }
    return removed;
  }
}

char* oa_settings_current_default_browser(void) {
  @autoreleasepool {
    NSString* handler = OpenArcWebHandler();
    return handler ? strdup(handler.UTF8String) : NULL;
  }
}

static void OpenArcSetWebHandler(NSURL* app) {
  for (NSString* scheme in @[ @"http", @"https" ]) {
    [NSWorkspace.sharedWorkspace setDefaultApplicationAtURL:app
                                       toOpenURLsWithScheme:scheme
                                          completionHandler:^(NSError* _Nullable __unused error) {
                                          }];
  }
}

static bool OpenArcMayChangeSystemHandlers(void) {
  for (NSString* argument in NSProcessInfo.processInfo.arguments) {
    if ([argument isEqualToString:@"--no-activate"] || [argument hasPrefix:@"--runtime-suffix="]) {
      return false;
    }
  }
  return true;
}

void oa_settings_set_default_browser(bool include_saved_pages) {
  @autoreleasepool {
    if (!OpenArcMayChangeSystemHandlers()) {
      return;
    }
    NSURL* app = NSBundle.mainBundle.bundleURL;
    if (!include_saved_pages) {
      OpenArcSetWebHandler(app);
      return;
    }
    NSWorkspace* workspace = NSWorkspace.sharedWorkspace;
    dispatch_group_t pending = dispatch_group_create();
    for (NSString* scheme in @[ @"http", @"https" ]) {
      dispatch_group_enter(pending);
      [workspace setDefaultApplicationAtURL:app
                      toOpenURLsWithScheme:scheme
                         completionHandler:^(NSError* _Nullable __unused error) {
                           dispatch_group_leave(pending);
                         }];
    }
    // Only ask for saved pages if the person accepted both web schemes.
    dispatch_group_notify(pending, dispatch_get_main_queue(), ^{
      if (!oa_settings_is_default_browser()) {
        return;
      }
      for (NSString* type in @[ @"public.html", @"public.xhtml" ]) {
        UTType* contentType = [UTType typeWithIdentifier:type];
        if (contentType) {
          [workspace setDefaultApplicationAtURL:app
                              toOpenContentType:contentType
                              completionHandler:^(NSError* _Nullable __unused error) {
                              }];
        }
      }
    });
  }
}

/// Settings ▸ Links' opt-in: on, the app opens `mailto:` links; off, Mail takes them back if the app had them.
void oa_settings_set_email_app(bool on) {
  @autoreleasepool {
    if (!OpenArcMayChangeSystemHandlers()) {
      return;
    }
    NSWorkspace* workspace = NSWorkspace.sharedWorkspace;
    NSURL* app = NSBundle.mainBundle.bundleURL.URLByStandardizingPath;
    if (on) {
      [workspace setDefaultApplicationAtURL:app
                       toOpenURLsWithScheme:@"mailto"
                          completionHandler:^(NSError* _Nullable __unused error) {
                          }];
      return;
    }
    NSURL* current = [workspace URLForApplicationToOpenURL:[NSURL URLWithString:@"mailto:"]];
    NSURL* mail = [workspace URLForApplicationWithBundleIdentifier:@"com.apple.mail"];
    if (mail && [current.URLByStandardizingPath isEqual:app]) {
      [workspace setDefaultApplicationAtURL:mail
                       toOpenURLsWithScheme:@"mailto"
                          completionHandler:^(NSError* _Nullable __unused error) {
                          }];
    }
  }
}

void oa_settings_set_default_browser_to(const char* bundle_identifier) {
  @autoreleasepool {
    if (!OpenArcMayChangeSystemHandlers() || !oa_settings_is_default_browser()) {
      return;
    }
    NSURL* app = [NSWorkspace.sharedWorkspace URLForApplicationWithBundleIdentifier:OpenArcString(bundle_identifier)];
    if (app) {
      OpenArcSetWebHandler(app);
    }
  }
}

/// A folder the person picks in an open panel that starts at `start`, or NULL when they cancel. Runs its own loop.
char* oa_settings_choose_directory(const char* start, const char* prompt) {
  @autoreleasepool {
    NSOpenPanel* panel = NSOpenPanel.openPanel;
    panel.canChooseFiles = NO;
    panel.canChooseDirectories = YES;
    panel.canCreateDirectories = YES;
    panel.allowsMultipleSelection = NO;
    if (prompt) {
      panel.prompt = OpenArcString(prompt);
    }
    if (start) {
      panel.directoryURL = [NSURL fileURLWithPath:OpenArcString(start) isDirectory:YES];
    }
    if ([panel runModal] != NSModalResponseOK || !panel.URL) {
      return NULL;
    }
    return strdup(panel.URL.path.UTF8String);
  }
}

/// A file the person picks in an open panel, of these extensions (comma-separated), or NULL when they cancel.
char* oa_settings_choose_file(const char* extensions, const char* title, const char* prompt) {
  @autoreleasepool {
    NSOpenPanel* panel = NSOpenPanel.openPanel;
    if (title) {
      panel.title = OpenArcString(title);
    }
    if (prompt) {
      panel.prompt = OpenArcString(prompt);
    }
    panel.canChooseFiles = YES;
    panel.canChooseDirectories = NO;
    panel.allowsMultipleSelection = NO;
    if (extensions) {
      NSMutableArray* types = [NSMutableArray array];
      for (NSString* extension in [OpenArcString(extensions) componentsSeparatedByString:@","]) {
        UTType* type = [UTType typeWithFilenameExtension:extension];
        if (type) {
          [types addObject:type];
        }
      }
      panel.allowedContentTypes = types;
    }
    if ([panel runModal] != NSModalResponseOK || !panel.URL) {
      return NULL;
    }
    return strdup(panel.URL.path.UTF8String);
  }
}

/// Shows the file in Finder, selected.
void oa_settings_reveal(const char* path) {
  @autoreleasepool {
    [NSWorkspace.sharedWorkspace activateFileViewerSelectingURLs:@[ [NSURL fileURLWithPath:OpenArcString(path)] ]];
  }
}

/// A modal alert with these buttons (a line each, the first the default): the index of the one pressed.
int oa_settings_alert(const char* title, const char* message, const char* buttons, int32_t cancel,
                      int32_t destructive) {
  @autoreleasepool {
    OAAlert* alert = [[OAAlert alloc] init];
    alert.messageText = OpenArcString(title) ?: @"";
    alert.informativeText = OpenArcString(message) ?: @"";
    for (NSString* button in [OpenArcString(buttons) componentsSeparatedByString:@"\n"]) {
      if (button.length) {
        NSInteger index = alert.buttons.count;
        NSButton* action = index == cancel ? [alert addCancelButtonWithTitle:button] : [alert addButtonWithTitle:button];
        action.hasDestructiveAction = index == destructive;
      }
    }
    return (int)([alert runModal] - NSAlertFirstButtonReturn);
  }
}

/// Calls `changed` on the main thread whenever this process changes the app's defaults.
void oa_settings_observe(void (*changed)(void)) {
  [NSNotificationCenter.defaultCenter addObserverForName:NSUserDefaultsDidChangeNotification
                                                  object:nil
                                                   queue:NSOperationQueue.mainQueue
                                              usingBlock:^(NSNotification* _Nonnull __unused note) {
                                                changed();
                                              }];
}

/// Shows the app icon of the asset or resource `name` in the Dock (NULL: the bundle's own), and tells the Dock tile
/// plug-in to read the stored choice again, as `BrowserAppIcon.apply` does.
void oa_settings_set_app_icon(const char* name) {
  @autoreleasepool {
    NSString* identifier = NSBundle.mainBundle.bundleIdentifier;
    if (identifier) {
      [NSDistributedNotificationCenter.defaultCenter
          postNotificationName:[identifier stringByAppendingString:@".appIconChanged"]
                        object:nil
                      userInfo:nil
            deliverImmediately:YES];
    }
    NSImage* image = name ? [NSImage imageNamed:OpenArcString(name)] : nil;
    NSApp.applicationIconImage = image ?: [NSImage imageNamed:@"AppIcon"];
  }
}

/// The accounts of the generic keychain items under `service`, a line each, read without their secrets (no prompt).
char* oa_settings_keychain_accounts(const char* service) {
  @autoreleasepool {
    NSDictionary* query = @{
      (id)kSecClass : (id)kSecClassGenericPassword,
      (id)kSecAttrService : OpenArcString(service),
      (id)kSecMatchLimit : (id)kSecMatchLimitAll,
      (id)kSecReturnAttributes : @YES,
    };
    CFTypeRef result = NULL;
    if (SecItemCopyMatching((__bridge CFDictionaryRef)query, &result) != errSecSuccess || !result) {
      return NULL;
    }
    NSArray* items = (__bridge_transfer NSArray*)result;
    NSMutableArray* accounts = [NSMutableArray array];
    for (NSDictionary* item in items) {
      NSString* account = item[(id)kSecAttrAccount];
      if ([account isKindOfClass:NSString.class]) {
        [accounts addObject:[account stringByReplacingOccurrencesOfString:@"\n" withString:@"\x1f"]];
      }
    }
    return accounts.count ? strdup([accounts componentsJoinedByString:@"\n"].UTF8String) : NULL;
  }
}

/// The secret of the generic keychain item `service`/`account` (any account when empty), or NULL.
uint8_t* oa_settings_keychain_data(const char* service, const char* account, size_t* length) {
  @autoreleasepool {
    NSMutableDictionary* query = [@{
      (id)kSecClass : (id)kSecClassGenericPassword,
      (id)kSecAttrService : OpenArcString(service),
      (id)kSecMatchLimit : (id)kSecMatchLimitOne,
      (id)kSecReturnData : @YES,
    } mutableCopy];
    // An empty account takes the service's item whatever its account, as another browser's key is found.
    if (account && account[0]) {
      query[(id)kSecAttrAccount] = OpenArcString(account);
    }
    CFTypeRef result = NULL;
    if (SecItemCopyMatching((__bridge CFDictionaryRef)query, &result) != errSecSuccess || !result) {
      return NULL;
    }
    NSData* data = (__bridge_transfer NSData*)result;
    uint8_t* bytes = malloc(MAX(data.length, 1));
    memcpy(bytes, data.bytes, data.length);
    *length = data.length;
    return bytes;
  }
}

/// Stores the secret of the generic keychain item `service`/`account` with `label`; NULL bytes delete the item.
bool oa_settings_keychain_set(const char* service, const char* account, const char* label, const uint8_t* bytes,
                              size_t length) {
  @autoreleasepool {
    NSDictionary* query = @{
      (id)kSecClass : (id)kSecClassGenericPassword,
      (id)kSecAttrService : OpenArcString(service),
      (id)kSecAttrAccount : OpenArcString(account),
    };
    if (!bytes) {
      OSStatus status = SecItemDelete((__bridge CFDictionaryRef)query);
      return status == errSecSuccess || status == errSecItemNotFound;
    }
    NSData* data = [NSData dataWithBytes:bytes length:length];
    OSStatus status =
        SecItemUpdate((__bridge CFDictionaryRef)query, (__bridge CFDictionaryRef) @{(id)kSecValueData : data});
    if (status == errSecSuccess) {
      return true;
    }
    if (status != errSecItemNotFound) {
      return false;
    }
    NSMutableDictionary* item = [query mutableCopy];
    item[(id)kSecValueData] = data;
    if (label) {
      item[(id)kSecAttrLabel] = OpenArcString(label);
    }
    return SecItemAdd((__bridge CFDictionaryRef)item, NULL) == errSecSuccess;
  }
}

/// Puts text on the general pasteboard.
@protocol OpenArcAuthenticationBridge
+ (void)askWithReason:(NSString*)reason completion:(void (^)(BOOL))completion;
@end

/// Touch ID or the Mac's password, through the Mac app the shell runs in (`OpenArcAuthentication`); `done` gets
/// whether the person proved it is them, false where nothing can ask.
void oa_settings_authenticate(const char* reason, void (*done)(void* context, bool ok), void* context) {
  Class bridge = NSClassFromString(@"OpenArcAuthentication");
  if (![bridge respondsToSelector:@selector(askWithReason:completion:)]) {
    done(context, false);
    return;
  }
  [(Class<OpenArcAuthenticationBridge>)bridge askWithReason:[NSString stringWithUTF8String:reason ?: ""]
                                                 completion:^(BOOL ok) {
                                                   done(context, ok);
                                                 }];
}

bool oa_settings_copy_link(const char* url) {
  @autoreleasepool {
    NSString* text = OpenArcString(url);
    if (!text.length) {
      return false;
    }
    NSPasteboard* board = NSPasteboard.generalPasteboard;
    [board clearContents];
    [board setString:text forType:NSPasteboardTypeURL];
    return [board setString:text forType:NSPasteboardTypeString];
  }
}

void oa_settings_copy_text(const char* text) {
  @autoreleasepool {
    [NSPasteboard.generalPasteboard clearContents];
    [NSPasteboard.generalPasteboard setString:OpenArcString(text) ?: @"" forType:NSPasteboardTypeString];
  }
}

/// Swaps a password sheet's secure field for a plain one showing the same text, and back, as the AppKit interface's
/// `BrowserPasswordVisibilityToggle`.
@interface OpenArcPasswordVisibilityToggle : NSObject
@property(nonatomic, strong) NSSecureTextField* secure;
@property(nonatomic, strong) NSTextField* plain;
@property(nonatomic) BOOL showing;
- (void)toggle:(NSButton*)sender;
@end

@implementation OpenArcPasswordVisibilityToggle
- (void)toggle:(NSButton*)sender {
  self.showing = sender.state == NSControlStateValueOn;
  if (self.showing) {
    self.plain.stringValue = self.secure.stringValue;
  } else {
    self.secure.stringValue = self.plain.stringValue;
  }
  self.plain.hidden = !self.showing;
  self.secure.hidden = self.showing;
}
@end

/// A label as `BrowserNativeControls.label` makes one: the system font at 13 pt in the label color.
static NSTextField* OpenArcSettingsLabel(NSString* text) {
  NSTextField* label = [NSTextField labelWithString:text];
  label.font = [NSFont systemFontOfSize:13 weight:NSFontWeightRegular];
  label.textColor = NSColor.labelColor;
  [label setContentCompressionResistancePriority:NSLayoutPriorityDefaultLow
                                  forOrientation:NSLayoutConstraintOrientationHorizontal];
  return label;
}

/// Settings ▸ Passwords' editor, as the AppKit interface's `presentPasswordEditor` builds it: Username and Password
/// beside their labels, Show Password under them, then Save, Cancel and Delete; a sheet on `view`'s window, or a modal
/// alert while another sheet is up. `labels` holds Username, Password, Show Password, Save, Cancel and Delete, a line
/// each. `done` gets 0 for Save, 1 for Cancel, 2 for Delete, with the username and password as typed.
void oa_settings_edit_login(void* view,
                            const char* title,
                            const char* username,
                            const char* password,
                            const char* labels,
                            void (*done)(void* context, int32_t choice, const char* username, const char* password),
                            void* context) {
  NSArray<NSString*>* words = [OpenArcString(labels) componentsSeparatedByString:@"\n"];
  if (words.count < 6) {
    done(context, 1, "", "");
    return;
  }
  NSTextField* usernameField = [NSTextField textFieldWithString:OpenArcString(username) ?: @""];
  NSSecureTextField* secure = [NSSecureTextField textFieldWithString:OpenArcString(password) ?: @""];
  NSTextField* plain = [NSTextField textFieldWithString:OpenArcString(password) ?: @""];
  plain.hidden = YES;
  for (NSTextField* field in @[ usernameField, secure, plain ]) {
    field.translatesAutoresizingMaskIntoConstraints = NO;
    [field.widthAnchor constraintEqualToConstant:240].active = YES;
  }
  NSView* passwordField = [[NSView alloc] init];
  for (NSTextField* field in @[ secure, plain ]) {
    [passwordField addSubview:field];
    [NSLayoutConstraint activateConstraints:@[
      [field.leadingAnchor constraintEqualToAnchor:passwordField.leadingAnchor],
      [field.trailingAnchor constraintEqualToAnchor:passwordField.trailingAnchor],
      [field.topAnchor constraintEqualToAnchor:passwordField.topAnchor],
      [field.bottomAnchor constraintEqualToAnchor:passwordField.bottomAnchor],
    ]];
  }
  OpenArcPasswordVisibilityToggle* toggle = [[OpenArcPasswordVisibilityToggle alloc] init];
  toggle.secure = secure;
  toggle.plain = plain;
  NSButton* show = [NSButton checkboxWithTitle:words[2] target:toggle action:@selector(toggle:)];
  NSGridView* grid = [NSGridView gridViewWithViews:@[
    @[ OpenArcSettingsLabel(words[0]), usernameField ],
    @[ OpenArcSettingsLabel(words[1]), passwordField ],
    @[ NSGridCell.emptyContentView, show ],
  ]];
  grid.rowSpacing = 8;
  grid.columnSpacing = 8;
  [grid columnAtIndex:0].xPlacement = NSGridCellPlacementTrailing;
  grid.rowAlignment = NSGridRowAlignmentFirstBaseline;
  [grid setFrameSize:grid.fittingSize];

  OAAlert* alert = [[OAAlert alloc] init];
  alert.messageText = OpenArcString(title) ?: @"";
  alert.accessoryView = grid;
  [alert addButtonWithTitle:words[3]];
  [alert addCancelButtonWithTitle:words[4]];
  NSButton* delete = [alert addButtonWithTitle:words[5]];
  delete.hasDestructiveAction = YES;
  alert.window.initialFirstResponder = secure;
  void (^finish)(NSModalResponse) = ^(NSModalResponse response) {
    NSInteger index = response - NSAlertFirstButtonReturn;
    int32_t choice = index == 0 ? 0 : index == 2 ? 2 : 1;
    NSString* typed = toggle.showing ? plain.stringValue : secure.stringValue;
    done(context, choice, usernameField.stringValue.UTF8String ?: "", typed.UTF8String ?: "");
  };
  NSWindow* window = ((__bridge NSView*)view).window;
  if (window && !window.attachedSheet) {
    [alert beginSheetModalForWindow:window completionHandler:finish];
  } else {
    finish([alert runModal]);
  }
}

/// A message with OK as a sheet on `view`'s window (a modal alert while another sheet is up), as the AppKit interface
/// tells a failed password edit.
void oa_settings_message_sheet(void* view, const char* title) {
  OAAlert* alert = [[OAAlert alloc] init];
  alert.messageText = OpenArcString(title) ?: @"";
  NSWindow* window = ((__bridge NSView*)view).window;
  if (window && !window.attachedSheet) {
    [alert beginSheetModalForWindow:window completionHandler:nil];
  } else {
    [alert runModal];
  }
}

/// The brand's blue and cream (`BrowserOnboardingPalette`).
static NSColor* OpenArcBrandBlue(void) {
  return [NSColor colorWithSRGBRed:0x31 / 255.0 green:0x39 / 255.0 blue:0xFB / 255.0 alpha:1];
}

static NSColor* OpenArcCream(void) {
  return [NSColor colorWithSRGBRed:0xFF / 255.0 green:0xFA / 255.0 blue:0xDD / 255.0 alpha:1];
}

/// Fine white grain at up to 7 % for the brand's blue fields, the same every time (`max_pictures.rs`'s sequence).
static NSColor* OpenArcGrain(void) {
  static NSColor* grain;
  static dispatch_once_t once;
  dispatch_once(&once, ^{
    const int side = 128;
    uint8_t* pixels = calloc(side * side * 4, 1);
    uint32_t state = 0x9e3779b9;
    for (int index = 0; index < side * side * 4; index += 4) {
      state ^= state << 13;
      state ^= state >> 17;
      state ^= state << 5;
      uint8_t alpha = (uint8_t)(state % 19);
      pixels[index] = pixels[index + 1] = pixels[index + 2] = pixels[index + 3] = alpha;
    }
    CGColorSpaceRef space = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
    CGContextRef context = CGBitmapContextCreate(pixels, side, side, 8, side * 4, space,
                                                 (CGBitmapInfo)kCGImageAlphaPremultipliedLast);
    CGImageRef image = CGBitmapContextCreateImage(context);
    grain = [NSColor colorWithPatternImage:[[NSImage alloc] initWithCGImage:image size:NSMakeSize(side / 2, side / 2)]];
    CGImageRelease(image);
    CGContextRelease(context);
    CGColorSpaceRelease(space);
    free(pixels);
  });
  return grain;
}

/// Settings ▸ Max's banner (`BrowserMaxBannerView`), `width` × `height` points: the brand's grained blue with a wavy
/// lower edge, cream sparkles and the word "Max" in the rounded heavy face, over the window's background.
uint8_t* oa_settings_max_banner_png(const char* word, double width, double height, double scale, bool dark,
                                    size_t* length) {
  @autoreleasepool {
    NSBitmapImageRep* bitmap =
        [[NSBitmapImageRep alloc] initWithBitmapDataPlanes:NULL
                                                pixelsWide:(NSInteger)ceil(width * scale)
                                                pixelsHigh:(NSInteger)ceil(height * scale)
                                             bitsPerSample:8
                                           samplesPerPixel:4
                                                  hasAlpha:YES
                                                  isPlanar:NO
                                            colorSpaceName:NSCalibratedRGBColorSpace
                                               bytesPerRow:0
                                              bitsPerPixel:0];
    bitmap.size = NSMakeSize(width, height);
    // GPUI takes a PNG's values as sRGB.
    bitmap = [bitmap bitmapImageRepByRetaggingWithColorSpace:NSColorSpace.sRGBColorSpace];
    [NSGraphicsContext saveGraphicsState];
    // Flipped, as the view draws: text and symbols right side up from the top left.
    NSGraphicsContext* bitmapGraphics = [NSGraphicsContext graphicsContextWithBitmapImageRep:bitmap];
    CGContextRef bitmapContext = bitmapGraphics.CGContext;
    CGContextTranslateCTM(bitmapContext, 0, height);
    CGContextScaleCTM(bitmapContext, 1, -1);
    NSGraphicsContext.currentContext = [NSGraphicsContext graphicsContextWithCGContext:bitmapContext flipped:YES];
    NSAppearance* appearance = [NSAppearance appearanceNamed:dark ? NSAppearanceNameDarkAqua : NSAppearanceNameAqua];
    [appearance performAsCurrentDrawingAppearance:^{
      NSRect bounds = NSMakeRect(0, 0, width, height);
      [[NSBezierPath bezierPathWithRoundedRect:bounds xRadius:10 yRadius:10] addClip];
      [NSColor.windowBackgroundColor setFill];
      NSRectFill(bounds);
      const CGFloat waveDepth = 4, waveLength = 14;
      const CGFloat fieldBottom = height - waveDepth * 2;
      NSBezierPath* field = [NSBezierPath bezierPath];
      [field moveToPoint:NSZeroPoint];
      [field lineToPoint:NSMakePoint(width, 0)];
      [field lineToPoint:NSMakePoint(width, fieldBottom)];
      CGFloat x = width;
      BOOL up = YES;
      while (x > 0) {
        CGFloat next = MAX(x - waveLength / 2, 0);
        CGFloat control = fieldBottom + (up ? -waveDepth : waveDepth);
        [field curveToPoint:NSMakePoint(next, fieldBottom)
              controlPoint1:NSMakePoint(x - waveLength / 6, control)
              controlPoint2:NSMakePoint(next + waveLength / 6, control)];
        x = next;
        up = !up;
      }
      [field closePath];
      [NSGraphicsContext saveGraphicsState];
      [field addClip];
      [OpenArcBrandBlue() setFill];
      NSRectFill(bounds);
      [OpenArcGrain() setFill];
      NSRectFillUsingOperation(bounds, NSCompositingOperationSourceOver);
      const CGFloat sparkles[7][3] = {{0.06, 0.22, 18}, {0.2, 0.68, 26}, {0.31, 0.2, 13}, {0.69, 0.18, 20},
                                      {0.8, 0.62, 24},  {0.93, 0.3, 15}, {0.5, 0.84, 11}};
      NSColor* sparkleColor = [OpenArcCream() colorWithAlphaComponent:0.55];
      for (int index = 0; index < 7; index++) {
        NSImageSymbolConfiguration* configuration = [[NSImageSymbolConfiguration
            configurationWithPointSize:sparkles[index][2]
                                weight:NSFontWeightBold]
            configurationByApplyingConfiguration:[NSImageSymbolConfiguration
                                                     configurationWithPaletteColors:@[ sparkleColor ]]];
        NSImage* symbol = [[NSImage imageWithSystemSymbolName:@"sparkle" accessibilityDescription:nil]
            imageWithSymbolConfiguration:configuration];
        if (!symbol) {
          continue;
        }
        NSPoint center = NSMakePoint(width * sparkles[index][0], (height - 8) * sparkles[index][1]);
        [symbol drawInRect:NSMakeRect(center.x - symbol.size.width / 2, center.y - symbol.size.height / 2,
                                      symbol.size.width, symbol.size.height)
                  fromRect:NSZeroRect
                 operation:NSCompositingOperationSourceOver
                  fraction:1
            respectFlipped:YES
                     hints:nil];
      }
      NSFont* base = [NSFont systemFontOfSize:56 weight:NSFontWeightHeavy];
      NSFontDescriptor* rounded = [base.fontDescriptor fontDescriptorWithDesign:NSFontDescriptorSystemDesignRounded];
      NSFont* font = rounded ? [NSFont fontWithDescriptor:rounded size:56] : base;
      NSAttributedString* title = [[NSAttributedString alloc]
          initWithString:OpenArcString(word) ?: @"Max"
              attributes:@{NSFontAttributeName : font, NSForegroundColorAttributeName : OpenArcCream(), NSKernAttributeName : @(-1)}];
      NSSize size = title.size;
      [title drawAtPoint:NSMakePoint(width / 2 - size.width / 2, fieldBottom / 2 - size.height / 2)];
      [NSGraphicsContext restoreGraphicsState];
    }];
    [NSGraphicsContext restoreGraphicsState];
    NSData* png = [bitmap representationUsingType:NSBitmapImageFileTypePNG properties:@{}];
    if (!png.length) {
      return NULL;
    }
    uint8_t* bytes = malloc(png.length);
    memcpy(bytes, png.bytes, png.length);
    *length = png.length;
    return bytes;
  }
}

/// An SF Symbol at `point_size`, `weight` and the symbol scale `symbol_scale` (`NSImageSymbolScale`: 1 small,
/// 2 medium, 3 large), as a toolbar item's image draws: black coverage at `scale` pixels a point, and its size.
uint8_t* oa_settings_symbol_png(const char* name, double point_size, double weight, int symbol_scale, double scale,
                                double* width, double* height, size_t* length) {
  @autoreleasepool {
    NSImageSymbolConfiguration* configuration = [[NSImageSymbolConfiguration
        configurationWithPointSize:point_size
                            weight:(NSFontWeight)weight
                             scale:(NSImageSymbolScale)symbol_scale]
        configurationByApplyingConfiguration:[NSImageSymbolConfiguration
                                                 configurationWithPaletteColors:@[ NSColor.blackColor ]]];
    NSImage* image = [[NSImage imageWithSystemSymbolName:OpenArcString(name) accessibilityDescription:nil]
        imageWithSymbolConfiguration:configuration];
    if (!image) {
      return NULL;
    }
    const NSSize size = image.size;
    NSBitmapImageRep* bitmap = [[NSBitmapImageRep alloc] initWithBitmapDataPlanes:NULL
                                                                       pixelsWide:(NSInteger)ceil(size.width * scale)
                                                                       pixelsHigh:(NSInteger)ceil(size.height * scale)
                                                                    bitsPerSample:8
                                                                  samplesPerPixel:4
                                                                         hasAlpha:YES
                                                                         isPlanar:NO
                                                                   colorSpaceName:NSCalibratedRGBColorSpace
                                                                      bytesPerRow:0
                                                                     bitsPerPixel:0];
    bitmap.size = NSMakeSize(bitmap.pixelsWide / scale, bitmap.pixelsHigh / scale);
    [NSGraphicsContext saveGraphicsState];
    NSGraphicsContext.currentContext = [NSGraphicsContext graphicsContextWithBitmapImageRep:bitmap];
    [image drawInRect:NSMakeRect(0, 0, size.width, size.height)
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

/// The version of the app's framework `name` (`Contents/Frameworks/<name>.framework`), or NULL.
char* oa_settings_framework_version(const char* name) {
  @autoreleasepool {
    NSString* path = [[NSBundle.mainBundle.privateFrameworksPath
        stringByAppendingPathComponent:OpenArcString(name)] stringByAppendingPathExtension:@"framework"];
    id value = [[NSBundle bundleWithPath:path] objectForInfoDictionaryKey:@"CFBundleShortVersionString"];
    return [value isKindOfClass:NSString.class] && [value length] ? strdup([value UTF8String]) : NULL;
  }
}

/// Text set as an `NSTextField` wrapping label sets it, `max_width` points wide at most: the system font at `size`
/// and `weight`, rounded when asked, in sRGB `red`, `green`, `blue`, `alpha`, aligned left (0) or centered (1). PNG
/// bytes at `scale` pixels a point, and the picture's size in points: the label's, and `below` points under it for
/// what the marks of some scripts draw under their line.
uint8_t* oa_settings_text_png(const char* text, double size, double weight, bool rounded, double red, double green,
                              double blue, double alpha, double max_width, int alignment, double below, double scale,
                              double* width, double* height, size_t* length) {
  @autoreleasepool {
    NSFont* font = [NSFont systemFontOfSize:size weight:(NSFontWeight)weight];
    if (rounded) {
      NSFontDescriptor* descriptor = [font.fontDescriptor fontDescriptorWithDesign:NSFontDescriptorSystemDesignRounded];
      font = (descriptor ? [NSFont fontWithDescriptor:descriptor size:size] : nil) ?: font;
    }
    NSMutableParagraphStyle* paragraph = [[NSMutableParagraphStyle alloc] init];
    paragraph.alignment = alignment == 1 ? NSTextAlignmentCenter : NSTextAlignmentLeft;
    NSAttributedString* string = [[NSAttributedString alloc]
        initWithString:OpenArcString(text) ?: @""
            attributes:@{
              NSFontAttributeName : font,
              NSForegroundColorAttributeName : [NSColor colorWithSRGBRed:red green:green blue:blue alpha:alpha],
              NSParagraphStyleAttributeName : paragraph,
            }];
    NSTextField* label = [NSTextField wrappingLabelWithString:@""];
    label.attributedStringValue = string;
    label.preferredMaxLayoutWidth = max_width;
    // As Auto Layout sizes a wrapping label: as wide as its text, at most `max_width`, as tall as its lines then.
    NSSize fitting = [label.cell cellSizeForBounds:NSMakeRect(0, 0, max_width, CGFLOAT_MAX)];
    fitting.width = ceil(MIN(MAX(fitting.width, 1), max_width));
    fitting.height = ceil(MAX(fitting.height, 1)) + below;
    label.frame = NSMakeRect(0, 0, fitting.width, fitting.height);
    NSBitmapImageRep* bitmap = [label bitmapImageRepForCachingDisplayInRect:label.bounds];
    if (!bitmap) {
      return NULL;
    }
    // Drawn at `scale`, whatever the screen's.
    bitmap = [[NSBitmapImageRep alloc] initWithBitmapDataPlanes:NULL
                                                     pixelsWide:(NSInteger)(fitting.width * scale)
                                                     pixelsHigh:(NSInteger)(fitting.height * scale)
                                                  bitsPerSample:8
                                                samplesPerPixel:4
                                                       hasAlpha:YES
                                                       isPlanar:NO
                                                 colorSpaceName:NSCalibratedRGBColorSpace
                                                    bytesPerRow:0
                                                   bitsPerPixel:0];
    bitmap.size = fitting;
    bitmap = [bitmap bitmapImageRepByRetaggingWithColorSpace:NSColorSpace.sRGBColorSpace];
    label.appearance = [NSAppearance appearanceNamed:NSAppearanceNameAqua];
    [label cacheDisplayInRect:label.bounds toBitmapImageRep:bitmap];
    NSData* png = [bitmap representationUsingType:NSBitmapImageFileTypePNG properties:@{}];
    if (!png.length) {
      return NULL;
    }
    uint8_t* bytes = malloc(png.length);
    memcpy(bytes, png.bytes, png.length);
    *width = fitting.width;
    *height = fitting.height;
    *length = png.length;
    return bytes;
  }
}

/// Keeps the light appearance on the window holding `view`, as the welcome does in dark mode too.
void oa_settings_light_window(void* view) {
  @autoreleasepool {
    ((__bridge NSView*)view).window.appearance = [NSAppearance appearanceNamed:NSAppearanceNameAqua];
  }
}

// MARK: Max's feature pictures (`BrowserMaxFeaturePicture`)

static NSColor* MaxInk(void) { return [NSColor colorWithSRGBRed:0.11 green:0.11 blue:0.16 alpha:1]; }
static NSColor* MaxGray(void) { return [NSColor colorWithSRGBRed:0.55 green:0.56 blue:0.62 alpha:1]; }
static NSColor* MaxLine(void) { return [NSColor colorWithSRGBRed:0.84 green:0.85 blue:0.89 alpha:1]; }
static NSColor* MaxBlue(void) { return [NSColor colorWithSRGBRed:0.25 green:0.3 blue:0.93 alpha:1]; }

static void MaxText(NSString* string, CGFloat size, NSFontWeight weight, NSColor* color, NSPoint point, CGFloat width) {
  NSMutableParagraphStyle* style = [[NSMutableParagraphStyle alloc] init];
  style.lineBreakMode = NSLineBreakByTruncatingTail;
  [[[NSAttributedString alloc] initWithString:string ?: @""
                                   attributes:@{
                                     NSFontAttributeName : [NSFont systemFontOfSize:size weight:weight],
                                     NSForegroundColorAttributeName : color,
                                     NSParagraphStyleAttributeName : style,
                                   }] drawInRect:NSMakeRect(point.x, point.y, MAX(width, 0), size * 1.4)];
}

static void MaxSymbol(NSString* name, CGFloat size, NSFontWeight weight, NSColor* color, NSRect rect) {
  NSImageSymbolConfiguration* configuration = [[NSImageSymbolConfiguration configurationWithPointSize:size weight:weight]
      configurationByApplyingConfiguration:[NSImageSymbolConfiguration configurationWithPaletteColors:@[ color ]]];
  NSImage* image = [[NSImage imageWithSystemSymbolName:name accessibilityDescription:nil]
      imageWithSymbolConfiguration:configuration];
  if (!image) {
    return;
  }
  [image drawInRect:NSMakeRect(NSMidX(rect) - image.size.width / 2, NSMidY(rect) - image.size.height / 2,
                               image.size.width, image.size.height)
           fromRect:NSZeroRect
          operation:NSCompositingOperationSourceOver
           fraction:1
     respectFlipped:YES
              hints:nil];
}

static void MaxRounded(NSRect rect, CGFloat radius) {
  [[NSBezierPath bezierPathWithRoundedRect:rect xRadius:radius yRadius:radius] fill];
}

static void MaxScene(NSString* feature, NSArray<NSString*>* strings, NSRect tile) {
  NSString* (^string)(NSUInteger) = ^NSString*(NSUInteger index) {
    return index < strings.count ? strings[index] : @"";
  };
  if ([feature isEqual:@"tidyTabs"]) {
    CGFloat midY = NSMidY(tile);
    NSBezierPath* wave = [NSBezierPath bezierPath];
    wave.lineWidth = 1.4;
    wave.lineCapStyle = NSLineCapStyleRound;
    [wave moveToPoint:NSMakePoint(NSMinX(tile) + 4, midY)];
    for (CGFloat x = NSMinX(tile) + 4; x < NSMinX(tile) + 50;) {
      x += 1;
      [wave lineToPoint:NSMakePoint(x, midY + sin((x - NSMinX(tile)) / 7 * 2 * M_PI) * 2)];
    }
    [[NSColor colorWithSRGBRed:0.55 green:0.5 blue:0.78 alpha:1] setStroke];
    [wave stroke];
    NSColor* accent = [NSColor colorWithSRGBRed:0.42 green:0.38 blue:0.62 alpha:1];
    MaxSymbol(@"paintbrush.pointed.fill", 11, NSFontWeightSemibold, accent,
              NSMakeRect(NSMinX(tile) + 54, midY - 8, 16, 16));
    MaxSymbol(@"xmark", 9, NSFontWeightBold, accent, NSMakeRect(NSMinX(tile) + 72, midY - 8, 14, 16));
  } else if ([feature isEqual:@"instantLinks"]) {
    [[NSColor colorWithSRGBRed:0.47 green:0.66 blue:0.79 alpha:1] setFill];
    NSRectFill(NSMakeRect(NSMinX(tile), NSMinY(tile), NSWidth(tile), 10));
    MaxSymbol(@"rays", 8, NSFontWeightRegular, MaxGray(), NSMakeRect(NSMinX(tile) + 5, NSMinY(tile) + 16, 10, 10));
    MaxText(string(0), 6.5, NSFontWeightMedium, MaxInk(), NSMakePoint(NSMinX(tile) + 17, NSMinY(tile) + 16),
            NSWidth(tile) - 20);
    [MaxLine() setFill];
    MaxRounded(NSMakeRect(NSMinX(tile) + 6, NSMinY(tile) + 32, NSWidth(tile) - 12, 6), 2);
    MaxRounded(NSMakeRect(NSMinX(tile) + 6, NSMinY(tile) + 43, NSWidth(tile) - 12, 6), 2);
  } else if ([feature isEqual:@"fiveSecondPreviews"]) {
    NSRect card = NSMakeRect(NSMinX(tile) + 10, NSMinY(tile) + 5, NSWidth(tile) - 20, NSHeight(tile) + 6);
    [NSColor.whiteColor setFill];
    MaxRounded(card, 3);
    NSRect picture = NSMakeRect(NSMinX(card) + 3, NSMinY(card) + 3, NSWidth(card) - 6, 22);
    [[[NSGradient alloc] initWithColors:@[
      [NSColor colorWithSRGBRed:0.36 green:0.27 blue:0.2 alpha:1],
      [NSColor colorWithSRGBRed:0.78 green:0.62 blue:0.42 alpha:1],
      [NSColor colorWithSRGBRed:0.3 green:0.24 blue:0.2 alpha:1]
    ]] drawInRect:picture angle:20];
    const CGFloat widths[3] = {0.92, 0.8, 0.88};
    for (int index = 0; index < 3; index++) {
      CGFloat y = NSMaxY(picture) + 5 + index * 6;
      [[MaxInk() colorWithAlphaComponent:0.75] setFill];
      [[NSBezierPath bezierPathWithOvalInRect:NSMakeRect(NSMinX(card) + 4, y + 0.5, 2, 2)] fill];
      [MaxLine() setFill];
      NSRectFill(NSMakeRect(NSMinX(card) + 9, y, (NSWidth(card) - 13) * widths[index], 3));
    }
  } else if ([feature isEqual:@"askOnPage"]) {
    NSRect bar = NSMakeRect(NSMinX(tile) + 6, NSMinY(tile) + 8, NSWidth(tile) - 12, 14);
    [MaxInk() setFill];
    MaxRounded(bar, 4);
    MaxSymbol(@"magnifyingglass", 6.5, NSFontWeightSemibold, [NSColor.whiteColor colorWithAlphaComponent:0.7],
              NSMakeRect(NSMinX(bar) + 3, NSMinY(bar) + 2, 10, 10));
    MaxText(string(0), 6.5, NSFontWeightMedium, NSColor.whiteColor, NSMakePoint(NSMinX(bar) + 14, NSMinY(bar) + 3),
            NSWidth(bar) - 16);
    NSRect answer = NSMakeRect(NSMinX(bar), NSMaxY(bar) + 3, NSWidth(bar), 24);
    [MaxInk() setFill];
    MaxRounded(answer, 4);
    MaxSymbol(@"sparkles", 6, NSFontWeightSemibold, [NSColor.whiteColor colorWithAlphaComponent:0.6],
              NSMakeRect(NSMinX(answer) + 3, NSMinY(answer) + 3, 8, 8));
    [[NSColor.whiteColor colorWithAlphaComponent:0.55] setFill];
    NSRectFillUsingOperation(NSMakeRect(NSMinX(answer) + 6, NSMinY(answer) + 12, NSWidth(answer) - 12, 3),
                             NSCompositingOperationSourceOver);
    NSRectFillUsingOperation(NSMakeRect(NSMinX(answer) + 6, NSMinY(answer) + 18, (NSWidth(answer) - 12) * 0.6, 3),
                             NSCompositingOperationSourceOver);
  } else if ([feature isEqual:@"tidyTabTitles"]) {
    NSRect pill = NSMakeRect(NSMinX(tile) + 5, NSMidY(tile) - 9, NSWidth(tile) - 10, 18);
    [NSColor.whiteColor setFill];
    MaxRounded(pill, 4);
    [[NSColor colorWithSRGBRed:0.45 green:0.18 blue:0.36 alpha:1] setFill];
    MaxRounded(NSMakeRect(NSMinX(pill) + 4, NSMidY(pill) - 3, 7, 6), 1.5);
    MaxText(string(0), 5.8, NSFontWeightBold, MaxBlue(), NSMakePoint(NSMinX(pill) + 14, NSMinY(pill) + 2),
            NSWidth(pill) - 16);
    MaxText(string(1), 5, NSFontWeightMedium, [MaxBlue() colorWithAlphaComponent:0.75],
            NSMakePoint(NSMinX(pill) + 14, NSMinY(pill) + 10), NSWidth(pill) - 16);
    [[NSColor.whiteColor colorWithAlphaComponent:0.85] setFill];
    const CGFloat points[6][2] = {{0.15, 0.2}, {0.42, 0.12}, {0.78, 0.18}, {0.88, 0.82}, {0.3, 0.86}, {0.6, 0.9}};
    for (int index = 0; index < 6; index++) {
      NSPoint center = NSMakePoint(NSMinX(tile) + NSWidth(tile) * points[index][0],
                                   NSMinY(tile) + NSHeight(tile) * points[index][1]);
      [[NSBezierPath bezierPathWithOvalInRect:NSMakeRect(center.x - 0.8, center.y - 0.8, 1.6, 1.6)] fill];
    }
  } else if ([feature isEqual:@"tidyDownloads"]) {
    NSRect card = NSMakeRect(NSMinX(tile) + 6, NSMidY(tile) - 14, NSWidth(tile) - 12, 28);
    [NSColor.whiteColor setFill];
    MaxRounded(card, 4);
    MaxText(string(0), 4.6, NSFontWeightMedium, MaxBlue(), NSMakePoint(NSMinX(card) + 4, NSMinY(card) + 3),
            NSWidth(card) - 22);
    MaxSymbol(@"arrow.uturn.backward", 4.5, NSFontWeightBold, MaxGray(), NSMakeRect(NSMaxX(card) - 15, NSMinY(card) + 3, 6, 6));
    MaxSymbol(@"xmark", 4.5, NSFontWeightBold, MaxGray(), NSMakeRect(NSMaxX(card) - 8, NSMinY(card) + 3, 6, 6));
    MaxText(string(1), 7, NSFontWeightSemibold, MaxInk(), NSMakePoint(NSMinX(card) + 4, NSMinY(card) + 10),
            NSWidth(card) - 8);
    [[[NSAttributedString alloc] initWithString:@"387404876.pdf"
                                     attributes:@{
                                       NSFontAttributeName : [NSFont systemFontOfSize:5],
                                       NSForegroundColorAttributeName : MaxGray(),
                                       NSStrikethroughStyleAttributeName : @(NSUnderlineStyleSingle),
                                     }] drawAtPoint:NSMakePoint(NSMinX(card) + 4, NSMinY(card) + 19)];
  }
}

/// A Max feature's picture in Settings (`BrowserMaxFeaturePicture`), `width` × `height` points: the feature's scene on
/// its colored tile in a white frame; `askAI` draws the command bar asking the assistant `strings[1]` in the color
/// `red`, `green`, `blue`; `badge` the brand square before Enable Max. `strings` are the scene's words, a line each.
uint8_t* oa_settings_max_picture_png(const char* feature, const char* strings, double red, double green, double blue,
                                     double width, double height, double scale, size_t* length) {
  @autoreleasepool {
    NSString* name = OpenArcString(feature) ?: @"";
    NSArray<NSString*>* words = [OpenArcString(strings) ?: @"" componentsSeparatedByString:@"\n"];
    NSBitmapImageRep* bitmap =
        [[NSBitmapImageRep alloc] initWithBitmapDataPlanes:NULL
                                                pixelsWide:(NSInteger)ceil(width * scale)
                                                pixelsHigh:(NSInteger)ceil(height * scale)
                                             bitsPerSample:8
                                           samplesPerPixel:4
                                                  hasAlpha:YES
                                                  isPlanar:NO
                                            colorSpaceName:NSCalibratedRGBColorSpace
                                               bytesPerRow:0
                                              bitsPerPixel:0];
    bitmap.size = NSMakeSize(width, height);
    bitmap = [bitmap bitmapImageRepByRetaggingWithColorSpace:NSColorSpace.sRGBColorSpace];
    [NSGraphicsContext saveGraphicsState];
    NSGraphicsContext* bitmapGraphics = [NSGraphicsContext graphicsContextWithBitmapImageRep:bitmap];
    CGContextRef context = bitmapGraphics.CGContext;
    CGContextTranslateCTM(context, 0, height);
    CGContextScaleCTM(context, 1, -1);
    NSGraphicsContext.currentContext = [NSGraphicsContext graphicsContextWithCGContext:context flipped:YES];
    NSRect bounds = NSMakeRect(0, 0, width, height);
    if ([name isEqual:@"badge"]) {
      [OpenArcBrandBlue() setFill];
      MaxRounded(bounds, 6);
      MaxSymbol(@"sparkles", 13, NSFontWeightSemibold, NSColor.whiteColor, bounds);
    } else {
      NSColor* background;
      NSColor* provider = [NSColor colorWithSRGBRed:red green:green blue:blue alpha:1];
      NSDictionary* tiles = @{
        @"tidyTabs" : [NSColor colorWithSRGBRed:0.85 green:0.82 blue:0.96 alpha:1],
        @"instantLinks" : [NSColor colorWithSRGBRed:0.93 green:0.95 blue:0.97 alpha:1],
        @"fiveSecondPreviews" : [NSColor colorWithSRGBRed:0.8 green:0.78 blue:0.96 alpha:1],
        @"askOnPage" : [NSColor colorWithSRGBRed:0.98 green:0.84 blue:0.62 alpha:1],
        @"tidyTabTitles" : [NSColor colorWithSRGBRed:0.6 green:0.43 blue:0.58 alpha:1],
        @"tidyDownloads" : OpenArcBrandBlue(),
      };
      background = [name isEqual:@"askAI"] ? ([provider blendedColorWithFraction:0.55 ofColor:NSColor.whiteColor] ?: provider)
                                           : (tiles[name] ?: NSColor.grayColor);
      [NSColor.whiteColor setFill];
      MaxRounded(bounds, 9);
      NSRect tile = NSInsetRect(bounds, 3, 3);
      [NSGraphicsContext saveGraphicsState];
      [[NSBezierPath bezierPathWithRoundedRect:tile xRadius:6.5 yRadius:6.5] addClip];
      [background setFill];
      NSRectFill(tile);
      if ([name isEqual:@"askAI"]) {
        NSRect bar = NSMakeRect(NSMinX(tile) + 6, NSMidY(tile) - 9, NSWidth(tile) + 10, 18);
        [NSColor.whiteColor setFill];
        MaxRounded(bar, 5);
        MaxSymbol(@"magnifyingglass", 7, NSFontWeightSemibold, MaxInk(), NSMakeRect(NSMinX(bar) + 4, NSMinY(bar) + 4, 10, 10));
        NSAttributedString* chipTitle = [[NSAttributedString alloc]
            initWithString:words.count > 1 ? words[1] : @""
                attributes:@{
                  NSFontAttributeName : [NSFont systemFontOfSize:5.5 weight:NSFontWeightBold],
                  NSForegroundColorAttributeName : NSColor.whiteColor,
                }];
        NSRect chip = NSMakeRect(NSMinX(bar) + 16, NSMinY(bar) + 4, chipTitle.size.width + 8, 10);
        [provider setFill];
        MaxRounded(chip, 5);
        [chipTitle drawAtPoint:NSMakePoint(NSMinX(chip) + 4, NSMinY(chip) + 1.5)];
        MaxText(words.count > 0 ? words[0] : @"", 6, NSFontWeightRegular, MaxGray(),
                NSMakePoint(NSMaxX(chip) + 3, NSMinY(bar) + 5), NSMaxX(bar) - NSMaxX(chip) - 4);
      } else {
        MaxScene(name, words, tile);
      }
      [NSGraphicsContext restoreGraphicsState];
    }
    [NSGraphicsContext restoreGraphicsState];
    NSData* png = [bitmap representationUsingType:NSBitmapImageFileTypePNG properties:@{}];
    if (!png.length) {
      return NULL;
    }
    uint8_t* bytes = malloc(png.length);
    memcpy(bytes, png.bytes, png.length);
    *length = png.length;
    return bytes;
  }
}

@protocol OpenArcFilterListsBridge
+ (void)refresh:(NSString*)lists force:(BOOL)force completion:(void (^)(BOOL))completion;
@end

void oa_settings_update_lists(const char* lists, bool force, void (*done)(void*, bool), void* context) {
  Class bridge = NSClassFromString(@"OpenArcFilterLists");
  if (![bridge respondsToSelector:@selector(refresh:force:completion:)]) {
    done(context, false);
    return;
  }
  [(Class<OpenArcFilterListsBridge>)bridge refresh:OpenArcString(lists) force:force completion:^(BOOL changed) {
    done(context, changed);
  }];
}
