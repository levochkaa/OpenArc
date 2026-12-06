// What the shell's Settings, About and welcome windows need from macOS: the app's defaults beyond flags, the app's
// pictures (its icon choices, other browsers' icons), the default browser, folders to choose and files to show.

#import <Cocoa/Cocoa.h>
#import <Security/Security.h>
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

/// Whether the app opens web links, as the system's default browser.
bool oa_settings_is_default_browser(void) {
  @autoreleasepool {
    NSURL* handler = [NSWorkspace.sharedWorkspace URLForApplicationToOpenURL:[NSURL URLWithString:@"https://"]];
    return handler && [[NSBundle bundleWithURL:handler].bundleIdentifier isEqual:NSBundle.mainBundle.bundleIdentifier];
  }
}

/// Asks the system to make the app the default browser; macOS confirms it with the person.
void oa_settings_set_default_browser(void) {
  @autoreleasepool {
    NSURL* app = NSBundle.mainBundle.bundleURL;
    for (NSString* scheme in @[ @"http", @"https" ]) {
      [NSWorkspace.sharedWorkspace setDefaultApplicationAtURL:app
                                         toOpenURLsWithScheme:scheme
                                            completionHandler:^(NSError* _Nullable __unused error) {
                                            }];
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
char* oa_settings_choose_file(const char* extensions) {
  @autoreleasepool {
    NSOpenPanel* panel = NSOpenPanel.openPanel;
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
int oa_settings_alert(const char* title, const char* message, const char* buttons) {
  @autoreleasepool {
    NSAlert* alert = [[NSAlert alloc] init];
    alert.messageText = OpenArcString(title) ?: @"";
    alert.informativeText = OpenArcString(message) ?: @"";
    for (NSString* button in [OpenArcString(buttons) componentsSeparatedByString:@"\n"]) {
      if (button.length) {
        [alert addButtonWithTitle:button];
      }
    }
    return (int)([alert runModal] - NSAlertFirstButtonReturn);
  }
}

/// Calls `changed` on the main thread whenever the app's defaults change, in this process or (for its own domain)
/// another one, as the `defaults` tool.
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

/// The secret of the generic keychain item `service`/`account`, or NULL.
uint8_t* oa_settings_keychain_data(const char* service, const char* account, size_t* length) {
  @autoreleasepool {
    NSDictionary* query = @{
      (id)kSecClass : (id)kSecClassGenericPassword,
      (id)kSecAttrService : OpenArcString(service),
      (id)kSecAttrAccount : OpenArcString(account),
      (id)kSecMatchLimit : (id)kSecMatchLimitOne,
      (id)kSecReturnData : @YES,
    };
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
void oa_settings_copy_text(const char* text) {
  @autoreleasepool {
    [NSPasteboard.generalPasteboard clearContents];
    [NSPasteboard.generalPasteboard setString:OpenArcString(text) ?: @"" forType:NSPasteboardTypeString];
  }
}

/// The brand's blue and cream (`BrowserOnboardingPalette`).
static NSColor* OpenArcBrandBlue(void) {
  return [NSColor colorWithSRGBRed:0x31 / 255.0 green:0x39 / 255.0 blue:0xFB / 255.0 alpha:1];
}

static NSColor* OpenArcCream(void) {
  return [NSColor colorWithSRGBRed:0xFF / 255.0 green:0xFA / 255.0 blue:0xDD / 255.0 alpha:1];
}

/// Fine white grain at up to 7 % for the brand's blue fields, as the Mac app draws it.
static NSColor* OpenArcGrain(void) {
  static NSColor* grain;
  static dispatch_once_t once;
  dispatch_once(&once, ^{
    const int side = 128;
    uint8_t* pixels = calloc(side * side * 4, 1);
    for (int index = 0; index < side * side * 4; index += 4) {
      uint8_t alpha = (uint8_t)arc4random_uniform(19);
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
/// bytes at `scale` pixels a point, and the label's size in points.
uint8_t* oa_settings_text_png(const char* text, double size, double weight, bool rounded, double red, double green,
                              double blue, double alpha, double max_width, int alignment, double scale, double* width,
                              double* height, size_t* length) {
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
    fitting.height = ceil(MAX(fitting.height, 1));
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
