// What the shell's menu commands need from macOS: Save Page As's panel, speech, the spelling checker and its panel,
// Stay On Top, and the find pasteboard.

#import <Cocoa/Cocoa.h>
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

/// An informational alert as a sheet over the window holding `view`, with OK.
void oa_native_alert_sheet(void* view, const char* title, const char* message) {
  NSAlert* alert = [[NSAlert alloc] init];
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
