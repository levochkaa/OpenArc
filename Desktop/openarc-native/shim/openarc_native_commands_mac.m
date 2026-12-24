// What the shell's menu commands need from macOS: Save Page As's panel, speech, the spelling checker and its panel,
// Stay On Top, and the find pasteboard.

#import <Cocoa/Cocoa.h>
#import "openarc_native_alert_mac.h"
#import <UniformTypeIdentifiers/UniformTypeIdentifiers.h>
#import <objc/runtime.h>

void oa_native_free(void* pointer);

static char* OpenArcCommandsCopyString(NSString* value) {
  return strdup((value ?: @"").UTF8String);
}

static NSWindow* OpenArcCommandsWindow(void* view) {
  return view ? ((__bridge NSView*)view).window : nil;
}

// MARK: Save Page As

/// The extension of each format: the complete page and HTML only are HTML, a single file is MHTML.
static NSString* OpenArcSaveExtension(NSInteger format) {
  return format == 1 ? @"mhtml" : @"html";
}

static UTType* OpenArcSaveType(NSInteger format) {
  return format == 1 ? ([UTType typeWithFilenameExtension:@"mhtml"] ?: UTTypeData) : UTTypeHTML;
}

/// Keeps the panel's name and type on the format the popup shows, as `SavePageFormatAccessoryController` does.
@interface OpenArcSaveFormatTarget : NSObject
@property(nonatomic, weak) NSSavePanel* panel;
@property(nonatomic, copy) NSString* baseName;
- (void)formatDidChange:(NSPopUpButton*)sender;
@end

@implementation OpenArcSaveFormatTarget
- (void)formatDidChange:(NSPopUpButton*)sender {
  NSInteger format = sender.selectedTag;
  NSString* name = self.panel.nameFieldStringValue.stringByDeletingPathExtension;
  if (name.length == 0) {
    name = self.baseName;
  }
  self.panel.allowedContentTypes = @[ OpenArcSaveType(format) ];
  self.panel.nameFieldStringValue = [name stringByAppendingPathExtension:OpenArcSaveExtension(format)];
}
@end

/// Save Page As's panel over the window holding `view`, as the Mac app's `PresentSavePagePanel` shows it: the
/// page's name, a Format popup (complete page, single file, HTML only). `done` gets the chosen path with the
/// format's extension and the format, or NULL when cancelled.
void oa_native_save_page_panel(void* view, const char* base_name, const char* title, const char* prompt,
                               const char* format_label, const char* complete, const char* single_file,
                               const char* html_only, void (*done)(void* context, const char* path, int format),
                               void* context) {
  @autoreleasepool {
    NSString* baseName = @(base_name ?: "");
    NSSavePanel* panel = [NSSavePanel savePanel];
    panel.title = @(title ?: "");
    panel.prompt = @(prompt ?: "");
    panel.canCreateDirectories = YES;
    panel.allowedContentTypes = @[ OpenArcSaveType(0) ];
    panel.nameFieldStringValue = [baseName stringByAppendingPathExtension:OpenArcSaveExtension(0)];

    NSTextField* label = [NSTextField labelWithString:@(format_label ?: "")];
    NSPopUpButton* popup = [[NSPopUpButton alloc] initWithFrame:NSZeroRect pullsDown:NO];
    const char* names[] = {complete, single_file, html_only};
    for (NSInteger index = 0; index < 3; index++) {
      [popup addItemWithTitle:@(names[index] ?: "")];
      [popup itemAtIndex:index].tag = index;
    }
    [popup selectItemAtIndex:0];
    OpenArcSaveFormatTarget* target = [[OpenArcSaveFormatTarget alloc] init];
    target.panel = panel;
    target.baseName = baseName;
    popup.target = target;
    popup.action = @selector(formatDidChange:);

    NSStackView* row = [[NSStackView alloc] init];
    row.translatesAutoresizingMaskIntoConstraints = NO;
    row.orientation = NSUserInterfaceLayoutOrientationHorizontal;
    row.alignment = NSLayoutAttributeFirstBaseline;
    row.spacing = 8;
    [row addArrangedSubview:label];
    [row addArrangedSubview:popup];
    NSView* accessory = [[NSView alloc] initWithFrame:NSMakeRect(0, 0, 320, 28)];
    [accessory addSubview:row];
    [NSLayoutConstraint activateConstraints:@[
      [row.centerXAnchor constraintEqualToAnchor:accessory.centerXAnchor],
      [row.topAnchor constraintEqualToAnchor:accessory.topAnchor],
      [row.bottomAnchor constraintEqualToAnchor:accessory.bottomAnchor],
    ]];
    panel.accessoryView = accessory;

    void (^finish)(NSModalResponse) = ^(NSModalResponse response) {
      (void)target;
      if (response != NSModalResponseOK || panel.URL == nil) {
        done(context, NULL, 0);
        return;
      }
      NSInteger format = popup.selectedTag;
      NSURL* url = panel.URL;
      if (url.pathExtension.length > 0) {
        url = url.URLByDeletingPathExtension;
      }
      url = [url URLByAppendingPathExtension:OpenArcSaveExtension(format)];
      done(context, url.path.UTF8String, (int)format);
    };
    NSWindow* window = OpenArcCommandsWindow(view) ?: NSApp.keyWindow;
    if (window != nil) {
      [panel beginSheetModalForWindow:window completionHandler:finish];
    } else {
      finish([panel runModal]);
    }
  }
}

// MARK: Speech

#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wdeprecated-declarations"
static NSSpeechSynthesizer* OpenArcSynthesizer(void) {
  static NSSpeechSynthesizer* synthesizer;
  if (synthesizer == nil) {
    synthesizer = [[NSSpeechSynthesizer alloc] init];
  }
  return synthesizer;
}

/// Edit ▸ Speech ▸ Start Speaking: the system voice reads `text`, as a text view's `startSpeaking:` does.
void oa_native_start_speaking(const char* text) {
  NSString* value = @(text ?: "");
  if (value.length == 0) {
    return;
  }
  [OpenArcSynthesizer() stopSpeaking];
  [OpenArcSynthesizer() startSpeakingString:value];
}

void oa_native_stop_speaking(void) {
  [OpenArcSynthesizer() stopSpeaking];
}

bool oa_native_is_speaking(void) {
  return NSSpeechSynthesizer.isAnyApplicationSpeaking && OpenArcSynthesizer().isSpeaking;
}
#pragma clang diagnostic pop

// MARK: Spelling and grammar

/// A document tag of the spelling checker, for words ignored in one document.
long oa_native_spell_document_tag(void) {
  return [NSSpellChecker uniqueSpellDocumentTag];
}

void oa_native_spell_close_document(long tag) {
  [NSSpellChecker.sharedSpellChecker closeSpellDocumentWithTag:tag];
}

void oa_native_beep(void) {
  NSBeep();
}

// Resolve only the item at the click. Leave the note and its stored attributes unchanged.
char* oa_native_detect_at(const char* text, size_t index, char** appName, char** action) {
  @autoreleasepool {
    NSString* paragraph = [NSString stringWithUTF8String:text];
    static NSDataDetector* detector;
    static dispatch_once_t once;
    dispatch_once(&once, ^{
      detector = [NSDataDetector dataDetectorWithTypes:NSTextCheckingTypeDate | NSTextCheckingTypePhoneNumber |
                                                      NSTextCheckingTypeAddress error:nil];
    });
    for (NSTextCheckingResult* match in [detector matchesInString:paragraph options:0
                                                           range:NSMakeRange(0, paragraph.length)]) {
      if (!NSLocationInRange(index, match.range)) continue;
      NSString* label = [paragraph substringWithRange:match.range];
      NSURL* url = nil;
      if (match.resultType == NSTextCheckingTypeDate) {
        label = [NSDateFormatter localizedStringFromDate:match.date dateStyle:NSDateFormatterLongStyle
                                               timeStyle:NSDateFormatterShortStyle];
        url = [NSURL URLWithString:[NSString stringWithFormat:@"calshow:%.0f", match.date.timeIntervalSinceReferenceDate]];
      } else if (match.resultType == NSTextCheckingTypePhoneNumber) {
        NSString* digits = [[match.phoneNumber componentsSeparatedByCharactersInSet:
            NSCharacterSet.decimalDigitCharacterSet.invertedSet] componentsJoinedByString:@""];
        if (digits.length) {
          url = [NSURL URLWithString:[NSString stringWithFormat:@"tel:%@%@",
              [match.phoneNumber hasPrefix:@"+"] ? @"+" : @"", digits]];
        }
      } else if (match.resultType == NSTextCheckingTypeAddress) {
        NSURLComponents* map = [NSURLComponents componentsWithString:@"maps://"];
        map.queryItems = @[[NSURLQueryItem queryItemWithName:@"q" value:label]];
        url = map.URL;
      }
      NSURL* app = url ? [NSWorkspace.sharedWorkspace URLForApplicationToOpenURL:url] : nil;
      NSString* name = app ? [NSFileManager.defaultManager displayNameAtPath:app.path] : nil;
      *appName = OpenArcCommandsCopyString([name.pathExtension.lowercaseString isEqualToString:@"app"]
          ? name.stringByDeletingPathExtension : name);
      *action = OpenArcCommandsCopyString(url.absoluteString);
      return OpenArcCommandsCopyString(label);
    }
    return NULL;
  }
}

/// What the checker finds in `text`: a line for each finding, "kind start length replacement" with UTF-16 offsets,
/// kind "s" for a misspelling, "g" for grammar, "c" for an automatic correction, "q" a smart quote, "d" a smart dash,
/// "r" a text replacement, "l" a link. `types` is NSTextCheckingTypes; `caret` is where the person is typing
/// (NSNotFound for none), which corrections and substitutions need. The caller frees the answer.
char* oa_native_check_text(const char* text, unsigned long long types, long tag, long caret) {
  @autoreleasepool {
    NSString* value = @(text ?: "");
    NSSpellChecker* checker = NSSpellChecker.sharedSpellChecker;
    NSDictionary* options = @{};
    NSOrthography* orthography = nil;
    NSInteger words = 0;
    NSArray<NSTextCheckingResult*>* results = [checker checkString:value
                                                             range:NSMakeRange(0, value.length)
                                                             types:(NSTextCheckingTypes)types
                                                           options:options
                                            inSpellDocumentWithTag:tag
                                                       orthography:&orthography
                                                         wordCount:&words];
    NSMutableString* lines = [NSMutableString string];
    for (NSTextCheckingResult* result in results) {
      NSString* kind = nil;
      NSString* replacement = @"";
      switch (result.resultType) {
        case NSTextCheckingTypeSpelling:
          kind = @"s";
          break;
        case NSTextCheckingTypeGrammar:
          kind = @"g";
          break;
        case NSTextCheckingTypeCorrection:
          kind = @"c";
          replacement = result.replacementString ?: @"";
          break;
        case NSTextCheckingTypeQuote:
          kind = @"q";
          replacement = result.replacementString ?: @"";
          break;
        case NSTextCheckingTypeDash:
          kind = @"d";
          replacement = result.replacementString ?: @"";
          break;
        case NSTextCheckingTypeReplacement:
          kind = @"r";
          replacement = result.replacementString ?: @"";
          break;
        case NSTextCheckingTypeLink:
          kind = @"l";
          replacement = result.URL.absoluteString ?: @"";
          break;
        default:
          break;
      }
      if (kind == nil) {
        continue;
      }
      if (result.resultType == NSTextCheckingTypeGrammar) {
        for (NSDictionary* detail in result.grammarDetails) {
          NSRange range = [detail[NSGrammarRange] rangeValue];
          [lines appendFormat:@"g %lu %lu \n", (unsigned long)(result.range.location + range.location),
                              (unsigned long)range.length];
        }
        continue;
      }
      // A correction or substitution waits until the word is done: never inside the word being typed.
      if (caret != NSNotFound && ([kind isEqualToString:@"c"] || [kind isEqualToString:@"r"]) &&
          NSMaxRange(result.range) >= (NSUInteger)caret) {
        continue;
      }
      replacement = [[replacement stringByReplacingOccurrencesOfString:@"\n" withString:@" "]
          stringByReplacingOccurrencesOfString:@"\r" withString:@" "];
      [lines appendFormat:@"%@ %lu %lu %@\n", kind, (unsigned long)result.range.location,
                          (unsigned long)result.range.length, replacement];
    }
    return OpenArcCommandsCopyString(lines);
  }
}

/// The checker's guesses for a misspelled `word`, a line each. The caller frees the answer.
char* oa_native_spell_guesses(const char* word, long tag) {
  @autoreleasepool {
    NSString* value = @(word ?: "");
    NSArray<NSString*>* guesses = [NSSpellChecker.sharedSpellChecker guessesForWordRange:NSMakeRange(0, value.length)
                                                                                inString:value
                                                                                language:nil
                                                                  inSpellDocumentWithTag:tag];
    return OpenArcCommandsCopyString([guesses componentsJoinedByString:@"\n"]);
  }
}

void oa_native_spell_ignore(const char* word, long tag) {
  [NSSpellChecker.sharedSpellChecker ignoreWord:@(word ?: "") inSpellDocumentWithTag:tag];
}

void oa_native_spell_learn(const char* word) {
  [NSSpellChecker.sharedSpellChecker learnWord:@(word ?: "")];
}

/// Shows the Spelling and Grammar panel on `word` (empty: no misspelling left).
void oa_native_spell_show_panel(const char* word) {
  NSSpellChecker* checker = NSSpellChecker.sharedSpellChecker;
  [checker updateSpellingPanelWithMisspelledWord:@(word ?: "")];
  [checker.spellingPanel orderFront:nil];
}

/// Whether the Spelling and Grammar panel is on screen.
bool oa_native_spell_panel_shown(void) {
  return NSSpellChecker.sharedSpellCheckerExists && NSSpellChecker.sharedSpellChecker.spellingPanel.isVisible;
}

static void (*OpenArcSpellingHandler)(void* context, int kind, const char* word);
static void* OpenArcSpellingContext;

static void OpenArcSendSpelling(int kind, id sender) {
  NSString* word = nil;
  if ([sender respondsToSelector:@selector(selectedCell)]) {
    word = [[sender selectedCell] stringValue];
  }
  if (OpenArcSpellingHandler != NULL) {
    OpenArcSpellingHandler(OpenArcSpellingContext, kind, (word ?: @"").UTF8String);
  }
}

static void OpenArcChangeSpelling(id self, SEL command, id sender) {
  (void)self;
  (void)command;
  OpenArcSendSpelling(0, sender);
}

static void OpenArcIgnoreSpelling(id self, SEL command, id sender) {
  (void)self;
  (void)command;
  OpenArcSendSpelling(1, sender);
}

/// The Spelling and Grammar panel's Change and Ignore go to the first responder that takes `changeSpelling:` and
/// `ignoreSpelling:`; the app's delegate, last in the chain, takes them for views that are not text views and hands
/// `handler` the word: kind 0 the correction to put in, 1 the word to ignore.
void oa_native_handle_spelling_panel(void (*handler)(void* context, int kind, const char* word), void* context) {
  OpenArcSpellingHandler = handler;
  OpenArcSpellingContext = context;
  Class delegateClass = [NSApp.delegate class];
  if (delegateClass == Nil) {
    return;
  }
  class_addMethod(delegateClass, @selector(changeSpelling:), (IMP)OpenArcChangeSpelling, "v@:@");
  class_addMethod(delegateClass, @selector(ignoreSpelling:), (IMP)OpenArcIgnoreSpelling, "v@:@");
}

/// Shows the Substitutions panel.
void oa_native_show_substitutions_panel(void) {
  [NSSpellChecker.sharedSpellChecker.substitutionsPanel orderFront:nil];
}

/// The system's own choices for text views (Keyboard ▸ Text Input): automatic correction, smart quotes and dashes,
/// text replacement, as bits 1, 2, 4 and 8.
int oa_native_text_substitution_defaults(void) {
  int bits = 0;
  if (NSSpellChecker.isAutomaticSpellingCorrectionEnabled) bits |= 1;
  if (NSSpellChecker.isAutomaticQuoteSubstitutionEnabled) bits |= 2;
  if (NSSpellChecker.isAutomaticDashSubstitutionEnabled) bits |= 4;
  if (NSSpellChecker.isAutomaticTextReplacementEnabled) bits |= 8;
  return bits;
}

// MARK: Windows and pasteboards

/// Window ▸ Stay On Top: the window holding `view` floats over other apps' windows, or goes back among them.
void oa_native_set_window_floating(void* view, bool floating) {
  NSWindow* window = OpenArcCommandsWindow(view);
  window.level = floating ? NSFloatingWindowLevel : NSNormalWindowLevel;
}

bool oa_native_window_floating(void* view) {
  return OpenArcCommandsWindow(view).level == NSFloatingWindowLevel;
}

/// Where the pointer is in the window holding `view`, in points from the window's top left, as the system has it now:
/// on any screen, over anything in the window or outside it. False without a window.
bool oa_native_pointer_in_window(void* view, double* x, double* y) {
  NSWindow* window = OpenArcCommandsWindow(view);
  if (!window) {
    return false;
  }
  const NSPoint point = window.mouseLocationOutsideOfEventStream;
  *x = point.x;
  *y = NSHeight(window.contentView.frame) - point.y;
  return true;
}

/// The find pasteboard's text, which Use Selection to Find fills; NULL without text. The caller frees the answer.
char* oa_native_find_pasteboard_string(void) {
  @autoreleasepool {
    NSString* text = [[NSPasteboard pasteboardWithName:NSPasteboardNameFind] stringForType:NSPasteboardTypeString];
    return text.length ? OpenArcCommandsCopyString(text) : NULL;
  }
}

long oa_native_find_pasteboard_change_count(void) {
  return [NSPasteboard pasteboardWithName:NSPasteboardNameFind].changeCount;
}

/// Puts `text` on the find pasteboard, as a text view's Use Selection for Find does.
void oa_native_set_find_pasteboard_string(const char* text) {
  NSPasteboard* pasteboard = [NSPasteboard pasteboardWithName:NSPasteboardNameFind];
  [pasteboard clearContents];
  [pasteboard setString:@(text ?: "") forType:NSPasteboardTypeString];
}

/// The system's version as Copy OpenArc Info writes it ("Version 26.1 (Build 25B78)"). The caller frees it.
char* oa_native_system_version(void) {
  return OpenArcCommandsCopyString(NSProcessInfo.processInfo.operatingSystemVersionString);
}

/// The titles, a line each, of the system's own windows open in this process: save, open and print panels, alerts. The
/// caller frees it.
char* oa_native_system_windows(void) {
  NSMutableArray<NSString*>* titles = [NSMutableArray array];
  for (NSWindow* window in NSApp.windows) {
    BOOL isPanel = [window isKindOfClass:NSSavePanel.class] || window == NSApp.modalWindow || window.sheetParent;
    if (!window.visible || !isPanel || [NSStringFromClass(window.class) hasPrefix:@"GPUI"]) {
      continue;
    }
    [titles addObject:[window.title stringByReplacingOccurrencesOfString:@"\n" withString:@" "]];
  }
  return OpenArcCommandsCopyString([titles componentsJoinedByString:@"\n"]);
}

// MARK: Look Up

/// A text view's Look Up: the system's definition panel for `text`, its baseline at (`x`, `y`) from the top left of
/// `view`.
void oa_native_look_up(void* view, double x, double y, const char* text) {
  NSView* target = (__bridge NSView*)view;
  NSPoint point = NSMakePoint(x, target.isFlipped ? y : target.bounds.size.height - y);
  NSAttributedString* string = [[NSAttributedString alloc] initWithString:@(text ?: "")];
  [target showDefinitionForAttributedString:string atPoint:point];
}

/// A text view's Share… for selected text: the system's share picker for the string, under `rect` (points from the
/// view's top left).
void oa_native_share_text(void* view, double x, double y, double width, double height, const char* text) {
  NSView* host = (__bridge NSView*)view;
  NSRect rect = NSMakeRect(x, host.isFlipped ? y : NSHeight(host.bounds) - y - height, width, height);
  NSSharingServicePicker* picker = [[NSSharingServicePicker alloc] initWithItems:@[ @(text ?: "") ]];
  [picker showRelativeToRect:rect ofView:host preferredEdge:NSRectEdgeMinY];
}

/// A text view that only stands where the selected text is, for the system's Translate to anchor to: it draws
/// nothing and takes no clicks.
@interface OATranslationAnchorView : NSTextView
@end

@implementation OATranslationAnchorView
- (NSView*)hitTest:(NSPoint)point {
  return nil;
}
- (BOOL)acceptsFirstResponder {
  return NO;
}
@end

static OATranslationAnchorView* translationAnchor;

/// A text view's Translate for selected text: AppKit's own translation popover, which only a text view offers,
/// shown for `text` over `rect` (points from the view's top left) through a text view of its own there that draws
/// nothing. False when the system offers no translation.
bool oa_native_translate(void* view, double x, double y, double width, double height, const char* text) {
  NSView* host = (__bridge NSView*)view;
  NSRect rect = NSMakeRect(x, host.isFlipped ? y : NSHeight(host.bounds) - y - height, MAX(width, 1),
                           MAX(height, 1));
  [translationAnchor removeFromSuperview];
  OATranslationAnchorView* anchor = [[OATranslationAnchorView alloc] initWithFrame:rect];
  anchor.string = @(text ?: "");
  anchor.editable = NO;
  anchor.selectable = YES;
  anchor.drawsBackground = NO;
  anchor.textColor = NSColor.clearColor;
  anchor.textContainerInset = NSZeroSize;
  [host addSubview:anchor];
  translationAnchor = anchor;
  [anchor setSelectedRange:NSMakeRange(0, anchor.string.length)];
  NSPoint inWindow = [anchor convertPoint:NSMakePoint(NSMidX(anchor.bounds), NSMidY(anchor.bounds)) toView:nil];
  NSEvent* event = [NSEvent mouseEventWithType:NSEventTypeRightMouseDown
                                      location:inWindow
                                 modifierFlags:0
                                     timestamp:NSProcessInfo.processInfo.systemUptime
                                  windowNumber:host.window.windowNumber
                                       context:nil
                                   eventNumber:0
                                    clickCount:1
                                      pressure:1];
  NSMenu* menu = [anchor menuForEvent:event];
  for (NSMenuItem* item in menu.itemArray) {
    NSString* selector = item.action ? NSStringFromSelector(item.action) : @"";
    if ([selector rangeOfString:@"ranslat"].location != NSNotFound) {
      return [NSApp sendAction:item.action to:item.target from:item];
    }
  }
  [anchor removeFromSuperview];
  translationAnchor = nil;
  return false;
}

// MARK: Capture in Portrait Mode

/// The color along a page picture's top edge, as `BrowserPortraitCaptureView.edgeColor(of:)` finds it: the top 3 %
/// averaged.
static NSColor* OpenArcPortraitEdgeColor(NSImage* page) {
  NSColor* fallback = [NSColor colorWithWhite:0.25 alpha:1];
  NSBitmapImageRep* bitmap = [[NSBitmapImageRep alloc] initWithBitmapDataPlanes:NULL
                                                                     pixelsWide:1
                                                                     pixelsHigh:1
                                                                  bitsPerSample:8
                                                                samplesPerPixel:4
                                                                       hasAlpha:YES
                                                                       isPlanar:NO
                                                                 colorSpaceName:NSDeviceRGBColorSpace
                                                                    bytesPerRow:0
                                                                   bitsPerPixel:0];
  if (bitmap == nil || page.size.height <= 0) {
    return fallback;
  }
  [NSGraphicsContext saveGraphicsState];
  NSGraphicsContext.currentContext = [NSGraphicsContext graphicsContextWithBitmapImageRep:bitmap];
  NSGraphicsContext.currentContext.imageInterpolation = NSImageInterpolationHigh;
  CGFloat strip = MAX(page.size.height * 0.03, 1);
  [page drawInRect:NSMakeRect(0, 0, 1, 1)
          fromRect:NSMakeRect(0, page.size.height - strip, page.size.width, strip)
         operation:NSCompositingOperationCopy
          fraction:1];
  [NSGraphicsContext restoreGraphicsState];
  return [[bitmap colorAtX:0 y:0] colorWithAlphaComponent:1] ?: fallback;
}

/// Capture in Portrait Mode's picture of a page's PNG, as `BrowserPortraitCaptureView.composed` draws it, on a
/// backdrop: `plain` 0 a gradient of `hue`, 1 gray, 2 black, 3 the main screen's desktop picture, 4 the color along the
/// page's top edge; with `watermark`, "OpenArc" in the bottom trailing corner. `width` by `height` points, or the
/// copy's size from the page's when `width` is 0. PNG bytes the caller frees, or NULL.
uint8_t* oa_native_portrait_compose(const uint8_t* png, size_t png_length, double hue, int plain, bool watermark,
                                    double width, double height, size_t* length) {
  *length = 0;
  NSImage* page = [[NSImage alloc] initWithData:[NSData dataWithBytes:png length:png_length]];
  if (page == nil || page.size.width <= 0 || page.size.height <= 0) {
    return NULL;
  }
  if (width <= 0) {
    width = MAX(page.size.width * 1.33, 960);
    height = width * 128 / 240;
  }
  NSImage* wallpaper = nil;
  if (plain == 3 && NSScreen.mainScreen != nil) {
    NSURL* url = [NSWorkspace.sharedWorkspace desktopImageURLForScreen:NSScreen.mainScreen];
    wallpaper = url ? [[NSImage alloc] initWithContentsOfURL:url] : nil;
    if (wallpaper.size.width <= 0 || wallpaper.size.height <= 0) {
      wallpaper = nil;
    }
  }
  NSArray<NSColor*>* backdrop;
  if (plain != 0) {
    NSColor* color = plain == 2   ? NSColor.blackColor
                     : plain == 4 ? OpenArcPortraitEdgeColor(page)
                                  : [NSColor colorWithWhite:0.25 alpha:1];
    backdrop = @[ color, [color blendedColorWithFraction:0.2 ofColor:NSColor.whiteColor] ?: color ];
  } else {
    backdrop = @[
      [NSColor colorWithHue:hue saturation:0.3 brightness:0.95 alpha:1],
      [NSColor colorWithHue:hue saturation:0.5 brightness:0.68 alpha:1]
    ];
  }
  NSSize canvas = NSMakeSize(width, height);
  NSImage* image = [[NSImage alloc] initWithSize:canvas];
  [image lockFocusFlipped:YES];
  if (wallpaper != nil) {
    // Fills the canvas, cut to its shape from the middle.
    CGFloat fill = MAX(canvas.width / wallpaper.size.width, canvas.height / wallpaper.size.height);
    NSSize drawn = NSMakeSize(wallpaper.size.width * fill, wallpaper.size.height * fill);
    [wallpaper drawInRect:NSMakeRect((canvas.width - drawn.width) / 2, (canvas.height - drawn.height) / 2, drawn.width,
                                     drawn.height)
                 fromRect:NSZeroRect
                operation:NSCompositingOperationCopy
                 fraction:1
           respectFlipped:YES
                    hints:@{NSImageHintInterpolation : @(NSImageInterpolationHigh)}];
  } else {
    [[[NSGradient alloc] initWithColors:backdrop] drawInRect:NSMakeRect(0, 0, canvas.width, canvas.height) angle:35];
  }
  CGFloat scale = MIN(canvas.width * 0.58 / page.size.width, canvas.height * 0.76 / page.size.height);
  NSSize size = NSMakeSize(page.size.width * scale, page.size.height * scale);
  NSRect frame = NSMakeRect((canvas.width - size.width) / 2, (canvas.height - size.height) / 2, size.width, size.height);
  CGFloat inset = canvas.width * 0.0085;
  CGFloat radius = canvas.width * 0.02;
  [[NSColor.whiteColor colorWithAlphaComponent:0.4] setFill];
  [[NSBezierPath bezierPathWithRoundedRect:NSInsetRect(frame, -inset, -inset)
                                   xRadius:radius + inset
                                   yRadius:radius + inset] fill];
  [NSGraphicsContext saveGraphicsState];
  [[NSBezierPath bezierPathWithRoundedRect:frame xRadius:radius yRadius:radius] addClip];
  [page drawInRect:frame fromRect:NSZeroRect operation:NSCompositingOperationSourceOver fraction:1 respectFlipped:YES
             hints:nil];
  [NSGraphicsContext restoreGraphicsState];
  if (watermark) {
    CGFloat fontSize = MAX(canvas.width * 0.016, 10);
    NSFont* base = [NSFont systemFontOfSize:fontSize weight:NSFontWeightSemibold];
    NSFontDescriptor* rounded = [base.fontDescriptor fontDescriptorWithDesign:NSFontDescriptorSystemDesignRounded];
    NSFont* font = rounded ? [NSFont fontWithDescriptor:rounded size:fontSize] : base;
    NSShadow* shadow = [[NSShadow alloc] init];
    shadow.shadowColor = [NSColor.blackColor colorWithAlphaComponent:0.35];
    shadow.shadowBlurRadius = fontSize * 0.4;
    NSAttributedString* mark = [[NSAttributedString alloc]
        initWithString:@"OpenArc"
            attributes:@{
              NSFontAttributeName : font ?: base,
              NSForegroundColorAttributeName : [NSColor.whiteColor colorWithAlphaComponent:0.8],
              NSShadowAttributeName : shadow
            }];
    CGFloat margin = canvas.width * 0.02;
    NSSize markSize = mark.size;
    [mark drawAtPoint:NSMakePoint(canvas.width - margin - markSize.width, canvas.height - margin - markSize.height)];
  }
  [image unlockFocus];
  NSData* tiff = image.TIFFRepresentation;
  NSData* data = tiff ? [[NSBitmapImageRep imageRepWithData:tiff] representationUsingType:NSBitmapImageFileTypePNG
                                                                              properties:@{}]
                      : nil;
  if (data.length == 0) {
    return NULL;
  }
  uint8_t* bytes = malloc(data.length);
  memcpy(bytes, data.bytes, data.length);
  *length = data.length;
  return bytes;
}

/// Capture in Portrait Mode's hue slider, `width` by 30 points at `scale`, as `BrowserPortraitHueSlider` draws it: a
/// gray and a black swatch at the ends, the rainbow track between them and the knob at `value` (0 to 1). PNG bytes
/// the caller frees, or NULL.
uint8_t* oa_native_portrait_slider(double value, double width, double scale, size_t* length) {
  *length = 0;
  NSInteger pixelsWide = (NSInteger)ceil(width * scale), pixelsHigh = (NSInteger)ceil(30 * scale);
  NSBitmapImageRep* bitmap = [[NSBitmapImageRep alloc] initWithBitmapDataPlanes:NULL
                                                                     pixelsWide:pixelsWide
                                                                     pixelsHigh:pixelsHigh
                                                                  bitsPerSample:8
                                                                samplesPerPixel:4
                                                                       hasAlpha:YES
                                                                       isPlanar:NO
                                                                 colorSpaceName:NSDeviceRGBColorSpace
                                                                    bytesPerRow:0
                                                                   bitsPerPixel:0];
  if (bitmap == nil) {
    return NULL;
  }
  bitmap.size = NSMakeSize(width, 30);
  NSGraphicsContext* context = [NSGraphicsContext graphicsContextWithBitmapImageRep:bitmap];
  [NSGraphicsContext saveGraphicsState];
  NSGraphicsContext.currentContext = context;
  // Flipped, as the slider's view is.
  NSAffineTransform* flip = [NSAffineTransform transform];
  [flip translateXBy:0 yBy:30];
  [flip scaleXBy:1 yBy:-1];
  [flip concat];
  [[NSColor colorWithWhite:0.25 alpha:1] setFill];
  [[NSBezierPath bezierPathWithOvalInRect:NSMakeRect(4, 5, 16, 16)] fill];
  [NSColor.blackColor setFill];
  [[NSBezierPath bezierPathWithOvalInRect:NSMakeRect(width - 20, 5, 16, 16)] fill];
  NSMutableArray<NSColor*>* stops = [NSMutableArray array];
  for (int step = 0; step <= 10; step++) {
    [stops addObject:[NSColor colorWithHue:step / 10.0 saturation:0.6 brightness:1 alpha:1]];
  }
  NSRect track = NSMakeRect(32, 7, MAX(width - 64, 0), 12);
  [[[NSGradient alloc] initWithColors:stops] drawInBezierPath:[NSBezierPath bezierPathWithRoundedRect:track
                                                                                               xRadius:6
                                                                                               yRadius:6]
                                                        angle:0];
  [NSColor.whiteColor setFill];
  CGFloat x = NSMinX(track) + NSWidth(track) * value - 12;
  [[NSBezierPath bezierPathWithOvalInRect:NSMakeRect(x, 1, 24, 24)] fill];
  [NSGraphicsContext restoreGraphicsState];
  NSData* data = [bitmap representationUsingType:NSBitmapImageFileTypePNG properties:@{}];
  if (data.length == 0) {
    return NULL;
  }
  uint8_t* bytes = malloc(data.length);
  memcpy(bytes, data.bytes, data.length);
  *length = data.length;
  return bytes;
}

// MARK: Restore Data

/// Help ▸ Restore Data's window, as the Mac app's `BrowserRestoreDataWindow`: the copies' dates in a pop-up, a note
/// and Restore, which asks first in a sheet and then calls `chosen` with the copy's index. One window: shown again
/// while it is open.
@interface OpenArcRestoreDataWindow : NSObject <NSWindowDelegate>
@property(nonatomic, strong) NSWindow* window;
@property(nonatomic, strong) NSPopUpButton* dates;
@property(nonatomic, copy) NSString* confirmFormat;
@property(nonatomic, copy) NSString* confirmDetail;
@property(nonatomic, copy) NSString* restart;
@property(nonatomic, copy) NSString* cancel;
@property(nonatomic) void (*chosen)(void*, int);
@property(nonatomic) void* context;
@end

static OpenArcRestoreDataWindow* OpenArcRestoreData;

/// Brings the window forward, activating the app as AppKit's does, unless the app runs with `--no-activate`.
static void OpenArcRestoreDataShow(NSWindow* window) {
  if ([NSProcessInfo.processInfo.arguments containsObject:@"--no-activate"]) {
    [window orderFront:nil];
    return;
  }
  [NSApp activateIgnoringOtherApps:YES];
  [window makeKeyAndOrderFront:nil];
}

@implementation OpenArcRestoreDataWindow
- (void)restorePressed:(id)sender {
  NSInteger index = self.dates.indexOfSelectedItem;
  if (index < 0 || self.window == nil) {
    return;
  }
  OAAlert* alert = [[OAAlert alloc] init];
  alert.messageText = [self.confirmFormat stringByReplacingOccurrencesOfString:@"%@"
                                                                    withString:self.dates.titleOfSelectedItem ?: @""];
  alert.informativeText = self.confirmDetail;
  [alert addButtonWithTitle:self.restart];
  [alert addCancelButtonWithTitle:self.cancel];
  [alert beginSheetModalForWindow:self.window
                completionHandler:^(NSModalResponse response) {
                  if (response == NSAlertFirstButtonReturn && self.chosen != NULL) {
                    self.chosen(self.context, (int)index);
                  }
                }];
}

- (void)windowWillClose:(NSNotification*)notification {
  self.window.delegate = nil;
  if (OpenArcRestoreData == self) {
    OpenArcRestoreData = nil;
  }
}
@end

/// `dates` holds a line per copy, newest first: its date in seconds since 1970, a tab, and its file's name for a copy
/// without a date. `context` lives as long as the app.
void oa_native_show_restore_data(const char* title, const char* dates, const char* note, const char* none,
                                 const char* restore, const char* confirm, const char* confirm_detail,
                                 const char* restart, const char* cancel, void (*chosen)(void*, int), void* context) {
  if (OpenArcRestoreData != nil) {
    OpenArcRestoreDataShow(OpenArcRestoreData.window);
    return;
  }
  OpenArcRestoreDataWindow* owner = [[OpenArcRestoreDataWindow alloc] init];
  owner.confirmFormat = @(confirm ?: "");
  owner.confirmDetail = @(confirm_detail ?: "");
  owner.restart = @(restart ?: "");
  owner.cancel = @(cancel ?: "");
  owner.chosen = chosen;
  owner.context = context;
  NSWindow* window = [[NSWindow alloc] initWithContentRect:NSMakeRect(0, 0, 360, 130)
                                                 styleMask:NSWindowStyleMaskTitled | NSWindowStyleMaskClosable
                                                   backing:NSBackingStoreBuffered
                                                     defer:NO];
  window.title = @(title ?: "");
  window.releasedWhenClosed = NO;
  window.delegate = owner;
  owner.window = window;
  NSPopUpButton* popup = [[NSPopUpButton alloc] initWithFrame:NSZeroRect pullsDown:NO];
  owner.dates = popup;
  NSDateFormatter* formatter = [[NSDateFormatter alloc] init];
  formatter.dateStyle = NSDateFormatterMediumStyle;
  formatter.timeStyle = NSDateFormatterShortStyle;
  NSInteger count = 0;
  for (NSString* line in [@(dates ?: "") componentsSeparatedByString:@"\n"]) {
    if (line.length == 0) {
      continue;
    }
    NSArray<NSString*>* parts = [line componentsSeparatedByString:@"\t"];
    double seconds = parts.firstObject.doubleValue;
    NSString* name = parts.count > 1 ? parts[1] : line;
    [popup addItemWithTitle:parts.firstObject.length > 0
                                ? [formatter stringFromDate:[NSDate dateWithTimeIntervalSince1970:seconds]]
                                : name];
    count++;
  }
  popup.enabled = count > 0;
  NSButton* button = [NSButton buttonWithTitle:@(restore ?: "") target:owner action:@selector(restorePressed:)];
  button.enabled = count > 0;
  NSTextField* label = [NSTextField wrappingLabelWithString:@(count > 0 ? (note ?: "") : (none ?: ""))];
  label.font = [NSFont systemFontOfSize:11];
  label.textColor = NSColor.secondaryLabelColor;
  label.preferredMaxLayoutWidth = 320;
  NSStackView* stack = [NSStackView stackViewWithViews:@[ popup, label, button ]];
  stack.orientation = NSUserInterfaceLayoutOrientationVertical;
  stack.alignment = NSLayoutAttributeLeading;
  stack.spacing = 12;
  stack.edgeInsets = NSEdgeInsetsMake(20, 20, 20, 20);
  [stack.widthAnchor constraintEqualToConstant:360].active = YES;
  window.contentView = stack;
  [stack layoutSubtreeIfNeeded];
  [window setContentSize:NSMakeSize(360, stack.fittingSize.height)];
  [window center];
  OpenArcRestoreData = owner;
  OpenArcRestoreDataShow(window);
}

// MARK: Undo

/// Calls `typed` for each key typed without Command or Control into a view that is not GPUI's (a web page's), as the
/// Mac app's undo target notes typing in a page field.
void oa_native_watch_page_typing(void (*typed)(void)) {
  static id monitor;
  if (monitor != nil) {
    return;
  }
  Class gpuiView = NSClassFromString(@"GPUIView");
  monitor = [NSEvent addLocalMonitorForEventsMatchingMask:NSEventMaskKeyDown
                                                  handler:^NSEvent*(NSEvent* event) {
                                                    NSResponder* responder = event.window.firstResponder;
                                                    BOOL modified = (event.modifierFlags & (NSEventModifierFlagCommand |
                                                                                            NSEventModifierFlagControl)) != 0;
                                                    if (!modified && [responder isKindOfClass:NSView.class] &&
                                                        (gpuiView == Nil || ![responder isKindOfClass:gpuiView])) {
                                                      typed();
                                                    }
                                                    return event;
                                                  }];
}

/// Calls `changed` with whether Command alone is held now, as each modifier changes in any of the app's windows, a page
/// with the keyboard too, and with false at each key or click: the Favorites' numbers show while it stays held.
void oa_native_watch_command_hold(void (*changed)(bool alone)) {
  static id monitor;
  if (monitor != nil) {
    return;
  }
  [NSNotificationCenter.defaultCenter addObserverForName:NSApplicationDidResignActiveNotification
                                                   object:nil
                                                    queue:nil
                                               usingBlock:^(NSNotification* note) { (void)note; changed(false); }];
  NSEventModifierFlags ignored = NSEventModifierFlagCapsLock | NSEventModifierFlagFunction | NSEventModifierFlagNumericPad;
  monitor = [NSEvent
      addLocalMonitorForEventsMatchingMask:NSEventMaskFlagsChanged | NSEventMaskKeyDown | NSEventMaskLeftMouseDown |
                                           NSEventMaskRightMouseDown
                                   handler:^NSEvent*(NSEvent* event) {
                                     NSEventModifierFlags flags =
                                         event.modifierFlags & NSEventModifierFlagDeviceIndependentFlagsMask & ~ignored;
                                     changed(event.type == NSEventTypeFlagsChanged &&
                                             flags == NSEventModifierFlagCommand);
                                     return event;
                                   }];
}

// MARK: Import and Export Notes

/// An open panel as a sheet over the window holding `view` (a modal panel without one): files with the
/// comma-separated `extensions` and folders, or folders alone when `files` is false. `done` gets the chosen paths,
/// a line each, or NULL when cancelled.
void oa_native_open_panel_sheet(void* view, bool files, bool multiple, const char* extensions, const char* prompt,
                                const char* message, void (*done)(void* context, const char* paths), void* context) {
  @autoreleasepool {
    NSOpenPanel* panel = [NSOpenPanel openPanel];
    panel.canChooseDirectories = YES;
    panel.canChooseFiles = files;
    panel.canCreateDirectories = !files;
    panel.allowsMultipleSelection = multiple;
    panel.prompt = @(prompt ?: "");
    panel.message = @(message ?: "");
    if (files && extensions != NULL && extensions[0] != 0) {
      NSMutableArray<UTType*>* types = [NSMutableArray array];
      for (NSString* extension in [@(extensions) componentsSeparatedByString:@","]) {
        UTType* type = [UTType typeWithFilenameExtension:extension];
        if (type != nil) {
          [types addObject:type];
        }
      }
      [types addObject:UTTypeFolder];
      panel.allowedContentTypes = types;
    }
    void (^finish)(NSModalResponse) = ^(NSModalResponse response) {
      if (response != NSModalResponseOK) {
        done(context, NULL);
        return;
      }
      NSMutableArray<NSString*>* paths = [NSMutableArray array];
      for (NSURL* url in panel.URLs) {
        [paths addObject:url.path];
      }
      done(context, [paths componentsJoinedByString:@"\n"].UTF8String);
    };
    NSWindow* window = OpenArcCommandsWindow(view);
    if (window != nil) {
      [panel beginSheetModalForWindow:window completionHandler:finish];
    } else {
      finish([panel runModal]);
    }
  }
}

// MARK: Save and open panels

/// The comma-separated `types`, each a uniform type identifier or else a filename extension, as content types.
static NSArray<UTType*>* OpenArcPanelTypes(const char* types) {
  NSMutableArray<UTType*>* found = [NSMutableArray array];
  if (types == NULL || types[0] == 0) {
    return found;
  }
  for (NSString* name in [@(types) componentsSeparatedByString:@","]) {
    UTType* type = [UTType typeWithIdentifier:name] ?: [UTType typeWithFilenameExtension:name];
    if (type != nil) {
      [found addObject:type];
    }
  }
  return found;
}

/// Begins `panel` as a sheet over the window holding `view`, or runs it modally without one.
static void OpenArcBeginPanel(NSSavePanel* panel, void* view, void (^finish)(NSModalResponse)) {
  NSWindow* window = OpenArcCommandsWindow(view);
  if (window != nil) {
    [panel beginSheetModalForWindow:window completionHandler:finish];
  } else {
    finish([panel runModal]);
  }
}

/// A save panel as a sheet over the window holding `view` (a modal panel without one), as the Mac app's
/// `NSSavePanel.beginSheetModal(for:)`: named `name`, of `types` (comma-separated identifiers or extensions), with
/// `title` and `message` when not empty. `done` gets the chosen path, or NULL when cancelled.
void oa_native_save_panel_sheet(void* view, const char* name, const char* types, const char* title,
                                const char* message, void (*done)(void* context, const char* path), void* context) {
  @autoreleasepool {
    NSSavePanel* panel = [NSSavePanel savePanel];
    NSArray<UTType*>* allowed = OpenArcPanelTypes(types);
    if (allowed.count > 0) {
      panel.allowedContentTypes = allowed;
    }
    if (title != NULL && title[0] != 0) {
      panel.title = @(title);
    }
    if (message != NULL && message[0] != 0) {
      panel.message = @(message);
    }
    panel.nameFieldStringValue = @(name ?: "");
    OpenArcBeginPanel(panel, view, ^(NSModalResponse response) {
      done(context, response == NSModalResponseOK && panel.URL != nil ? panel.URL.path.UTF8String : NULL);
    });
  }
}

/// An open panel for files alone as a sheet over the window holding `view` (a modal panel without one), as the Mac
/// app's `NSOpenPanel.beginSheetModal(for:)`: of `types` (comma-separated identifiers or extensions), several when
/// `multiple`, with `message` when not empty. `done` gets the chosen paths, a line each, or NULL when cancelled.
void oa_native_file_panel_sheet(void* view, bool multiple, const char* types, const char* message,
                                void (*done)(void* context, const char* paths), void* context) {
  @autoreleasepool {
    NSOpenPanel* panel = [NSOpenPanel openPanel];
    NSArray<UTType*>* allowed = OpenArcPanelTypes(types);
    if (allowed.count > 0) {
      panel.allowedContentTypes = allowed;
    }
    panel.allowsMultipleSelection = multiple;
    panel.canChooseDirectories = NO;
    panel.canChooseFiles = YES;
    if (message != NULL && message[0] != 0) {
      panel.message = @(message);
    }
    OpenArcBeginPanel(panel, view, ^(NSModalResponse response) {
      if (response != NSModalResponseOK) {
        done(context, NULL);
        return;
      }
      NSMutableArray<NSString*>* paths = [NSMutableArray array];
      for (NSURL* url in panel.URLs) {
        [paths addObject:url.path];
      }
      done(context, [paths componentsJoinedByString:@"\n"].UTF8String);
    });
  }
}

/// An informational alert as a sheet over the window holding `view`, with OK.
void oa_native_alert_sheet(void* view, const char* title, const char* message) {
  OAAlert* alert = [[OAAlert alloc] init];
  alert.messageText = @(title ?: "");
  alert.informativeText = @(message ?: "");
  NSWindow* window = OpenArcCommandsWindow(view);
  if (window != nil) {
    [alert beginSheetModalForWindow:window completionHandler:nil];
  } else {
    [alert runModal];
  }
}

/// Sets a file's creation and modification dates, in seconds since 1970.
void oa_native_set_file_dates(const char* path, double created, double modified) {
  [NSFileManager.defaultManager
      setAttributes:@{
        NSFileCreationDate : [NSDate dateWithTimeIntervalSince1970:created],
        NSFileModificationDate : [NSDate dateWithTimeIntervalSince1970:modified],
      }
       ofItemAtPath:@(path ?: "")
              error:nil];
}

/// An HTML file's text in a note's terms, as JSON: `{"paragraphs": [{"block": "paragraph"|"heading"|"bulleted"|
/// "numbered", "level": n, "runs": [{"text", "bold", "italic", "underline", "strike", "link", "image"}]}],
/// "images": {"id": base64}}`, read as the Mac app's `BrowserNotesImport.noteText(fromHTMLText:)` reads it: lists
/// from the paragraphs' text lists, headings from large bold text, embedded pictures as the note's own. NULL when
/// the data is no HTML. The caller frees the answer.
char* oa_native_html_note_paragraphs(const uint8_t* bytes, size_t length) {
  @autoreleasepool {
    NSData* data = [NSData dataWithBytes:bytes length:length];
    NSAttributedString* text = [[NSAttributedString alloc]
              initWithData:data
                   options:@{
                     NSDocumentTypeDocumentAttribute : NSHTMLTextDocumentType,
                     NSCharacterEncodingDocumentAttribute : @(NSUTF8StringEncoding),
                   }
        documentAttributes:nil
                     error:nil];
    if (text == nil) {
      return NULL;
    }
    NSString* source = text.string;
    NSMutableArray* paragraphs = [NSMutableArray array];
    NSMutableDictionary* images = [NSMutableDictionary dictionary];
    NSUInteger location = 0;
    while (location < source.length) {
      NSRange paragraph = [source paragraphRangeForRange:NSMakeRange(location, 0)];
      location = NSMaxRange(paragraph);
      NSRange content = paragraph;
      while (content.length > 0) {
        unichar last = [source characterAtIndex:NSMaxRange(content) - 1];
        if (last != 10 && last != 13 && last != 0x2029) {
          break;
        }
        content.length -= 1;
      }
      NSParagraphStyle* style = [text attribute:NSParagraphStyleAttributeName
                                        atIndex:paragraph.location
                                 effectiveRange:nil];
      NSString* block = @"paragraph";
      NSInteger level = 0;
      if (style.textLists.count > 0) {
        NSTextList* list = style.textLists.lastObject;
        level = MIN((NSInteger)style.textLists.count - 1, 3);
        block = list.isOrdered ? @"numbered" : @"bulleted";
        NSString* marker = [source substringWithRange:content];
        if ([marker hasPrefix:@"\t"]) {
          NSRange tab = [marker rangeOfString:@"\t" options:0 range:NSMakeRange(1, marker.length - 1)];
          if (tab.location != NSNotFound) {
            content.location += tab.location + 1;
            content.length -= tab.location + 1;
          }
        }
      } else if (content.length > 0) {
        NSFont* font = [text attribute:NSFontAttributeName atIndex:content.location effectiveRange:nil];
        if ((font.fontDescriptor.symbolicTraits & NSFontDescriptorTraitBold) != 0) {
          CGFloat size = font.pointSize;
          if (size >= 22) {
            block = @"heading", level = 1;
          } else if (size >= 17) {
            block = @"heading", level = 2;
          } else if (size >= 14.5) {
            block = @"heading", level = 3;
          }
        }
      }
      BOOL plainBlock = [block isEqualToString:@"paragraph"] || [block isEqualToString:@"bulleted"] ||
                        [block isEqualToString:@"numbered"];
      NSMutableArray* runs = [NSMutableArray array];
      [text enumerateAttributesInRange:content
                               options:0
                            usingBlock:^(NSDictionary<NSAttributedStringKey, id>* attributes, NSRange range,
                                         BOOL* stop) {
                              (void)stop;
                              NSMutableDictionary* run = [NSMutableDictionary dictionary];
                              run[@"text"] = [source substringWithRange:range];
                              NSFont* font = attributes[NSFontAttributeName];
                              NSFontDescriptorSymbolicTraits traits = font.fontDescriptor.symbolicTraits;
                              run[@"bold"] = @(plainBlock && (traits & NSFontDescriptorTraitBold) != 0);
                              run[@"italic"] = @((traits & NSFontDescriptorTraitItalic) != 0);
                              id link = attributes[NSLinkAttributeName];
                              NSString* linkText = [link isKindOfClass:NSURL.class] ? [(NSURL*)link absoluteString]
                                                   : [link isKindOfClass:NSString.class] ? link
                                                                                         : nil;
                              run[@"underline"] =
                                  @(linkText == nil && [attributes[NSUnderlineStyleAttributeName] integerValue] != 0);
                              run[@"strike"] = @([attributes[NSStrikethroughStyleAttributeName] integerValue] != 0);
                              if (linkText != nil) {
                                run[@"link"] = linkText;
                              }
                              NSTextAttachment* attachment = attributes[NSAttachmentAttributeName];
                              if (attachment != nil) {
                                NSData* picture = attachment.fileWrapper.regularFileContents;
                                if (picture == nil && attachment.image != nil) {
                                  NSData* tiff = attachment.image.TIFFRepresentation;
                                  picture = [[NSBitmapImageRep imageRepWithData:tiff]
                                      representationUsingType:NSBitmapImageFileTypePNG
                                                   properties:@{}];
                                }
                                if (picture != nil) {
                                  NSString* identifier = NSUUID.UUID.UUIDString;
                                  images[identifier] = [picture base64EncodedStringWithOptions:0];
                                  run[@"image"] = identifier;
                                }
                              }
                              [runs addObject:run];
                            }];
      [paragraphs addObject:@{@"block" : block, @"level" : @(level), @"runs" : runs}];
    }
    NSData* json = [NSJSONSerialization dataWithJSONObject:@{@"paragraphs" : paragraphs, @"images" : images}
                                                   options:0
                                                     error:nil];
    if (json == nil) {
      return NULL;
    }
    return OpenArcCommandsCopyString([[NSString alloc] initWithData:json encoding:NSUTF8StringEncoding]);
  }
}

// MARK: Tooltips

/// Gives the text of each tooltip rectangle a view holds for one group of controls.
@interface OpenArcToolTipOwner : NSObject
@property(nonatomic, strong) NSMutableDictionary<NSNumber*, NSString*>* texts;
@end

@implementation OpenArcToolTipOwner
- (NSString*)view:(NSView*)view stringForToolTip:(NSToolTipTag)tag point:(NSPoint)point userData:(void*)data {
  (void)view;
  (void)point;
  (void)data;
  return self.texts[@(tag)] ?: @"";
}
@end

/// The system's tooltips over parts of the view: `count` rectangles (x, y, width, height from the view's top left,
/// in points) with their texts, a line each, for one `group` of controls, replacing the group's earlier ones, as
/// an AppKit view's `toolTip` shows them.
void oa_native_set_tool_tips(void* view, const char* group, const double* rects, const char* texts, int count) {
  static NSMapTable<NSView*, NSMutableDictionary<NSString*, OpenArcToolTipOwner*>*>* owners;
  if (owners == nil) {
    owners = [NSMapTable weakToStrongObjectsMapTable];
  }
  NSView* target = (__bridge NSView*)view;
  NSMutableDictionary<NSString*, OpenArcToolTipOwner*>* groups = [owners objectForKey:target];
  if (groups == nil) {
    groups = [NSMutableDictionary dictionary];
    [owners setObject:groups forKey:target];
  }
  NSString* name = @(group ?: "");
  OpenArcToolTipOwner* owner = groups[name];
  if (owner == nil) {
    owner = [[OpenArcToolTipOwner alloc] init];
    owner.texts = [NSMutableDictionary dictionary];
    groups[name] = owner;
  }
  for (NSNumber* tag in owner.texts.allKeys) {
    [target removeToolTip:tag.integerValue];
  }
  [owner.texts removeAllObjects];
  NSArray<NSString*>* lines = [@(texts ?: "") componentsSeparatedByString:@"\n"];
  for (int index = 0; index < count && index < (int)lines.count; index++) {
    const double* rect = rects + index * 4;
    CGFloat y = target.isFlipped ? rect[1] : target.bounds.size.height - rect[1] - rect[3];
    NSToolTipTag tag = [target addToolTipRect:NSMakeRect(rect[0], y, rect[2], rect[3]) owner:owner userData:NULL];
    owner.texts[@(tag)] = lines[index];
  }
}
