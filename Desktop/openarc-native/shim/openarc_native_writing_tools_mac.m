// Writing Tools for text the shell draws itself: an NSWritingToolsCoordinator on the window's view (macOS 15.2 and
// later), its delegate asking the shell for the text, the selection and where text is, and handing it the changes.
// One coordinator a view; the shell answers for whichever editor has the keyboard there.

#import <AppKit/AppKit.h>
#import <objc/runtime.h>

typedef struct {
  /// The text (UTF-8, freed with `free_text`) and the selection, in UTF-16 units; NULL without an editor.
  char* (*text)(void* view, long* selection_start, long* selection_length);
  void (*free_text)(char* text);
  void (*replace)(void* view, long start, long length, const char* text);
  void (*select)(void* view, long start, long length);
  /// Up to `max` rectangles (x, y, width, height in points from the view's top left) of a range; their count.
  long (*rects)(void* view, long start, long length, double* out, long max);
  /// The UTF-16 offset at a point (points from the view's top left), or -1.
  long (*index_at)(void* view, double x, double y);
  /// Writing Tools works on the text (1) or has let go of it (0).
  void (*active)(void* view, int active);
} OAWritingToolsCallbacks;

static OAWritingToolsCallbacks OAWritingTools;
static char OAWritingToolsKey;

API_AVAILABLE(macos(15.2))
@interface OAWritingToolsDelegate : NSObject <NSWritingToolsCoordinatorDelegate>
@property(nonatomic, unsafe_unretained) NSView* view;
/// The context last handed out, which a point's offset belongs to.
@property(nonatomic, strong) NSUUID* contextIdentifier;
@end

@implementation OAWritingToolsDelegate

- (NSArray<NSBezierPath*>*)pathsForRange:(NSRange)range underline:(BOOL)underline {
  double rects[4 * 64];
  long count = OAWritingTools.rects((__bridge void*)self.view, (long)range.location, (long)range.length, rects, 64);
  NSMutableArray<NSBezierPath*>* paths = [NSMutableArray array];
  BOOL flipped = self.view.isFlipped;
  CGFloat height = NSHeight(self.view.bounds);
  for (long index = 0; index < count; index++) {
    double* rect = rects + index * 4;
    NSRect frame = NSMakeRect(rect[0], flipped ? rect[1] : height - rect[1] - rect[3], rect[2], rect[3]);
    if (underline) {
      CGFloat bottom = flipped ? NSMaxY(frame) - 1 : NSMinY(frame);
      frame = NSMakeRect(NSMinX(frame), bottom, NSWidth(frame), 1);
    }
    [paths addObject:[NSBezierPath bezierPathWithRect:frame]];
  }
  return paths;
}

- (void)writingToolsCoordinator:(NSWritingToolsCoordinator*)writingToolsCoordinator
            requestsContextsForScope:(NSWritingToolsCoordinatorContextScope)scope
                          completion:(void (^)(NSArray<NSWritingToolsCoordinatorContext*>*))completion {
  long start = 0, length = 0;
  char* text = OAWritingTools.text((__bridge void*)self.view, &start, &length);
  if (text == NULL) {
    completion(@[]);
    return;
  }
  NSString* string = @(text);
  OAWritingTools.free_text(text);
  // The whole text, with the part to work on: the selection, or all of it without one.
  NSRange range = NSMakeRange(0, string.length);
  if (scope == NSWritingToolsCoordinatorContextScopeUserSelection && length > 0 &&
      (NSUInteger)(start + length) <= string.length) {
    range = NSMakeRange((NSUInteger)start, (NSUInteger)length);
  }
  NSAttributedString* attributed = [[NSAttributedString alloc] initWithString:string];
  NSWritingToolsCoordinatorContext* context = [[NSWritingToolsCoordinatorContext alloc] initWithAttributedString:attributed
                                                                                                          range:range];
  self.contextIdentifier = context.identifier;
  completion(@[ context ]);
}

- (void)writingToolsCoordinator:(NSWritingToolsCoordinator*)writingToolsCoordinator
                   replaceRange:(NSRange)range
                      inContext:(NSWritingToolsCoordinatorContext*)context
                   proposedText:(NSAttributedString*)replacementText
                         reason:(NSWritingToolsCoordinatorTextReplacementReason)reason
            animationParameters:(NSWritingToolsCoordinatorAnimationParameters*)animationParameters
                     completion:(void (^)(NSAttributedString*))completion {
  OAWritingTools.replace((__bridge void*)self.view, (long)range.location, (long)range.length,
                         replacementText.string.UTF8String ?: "");
  completion(replacementText);
}

- (void)writingToolsCoordinator:(NSWritingToolsCoordinator*)writingToolsCoordinator
                   selectRanges:(NSArray<NSValue*>*)ranges
                      inContext:(NSWritingToolsCoordinatorContext*)context
                     completion:(void (^)(void))completion {
  NSRange range = ranges.firstObject.rangeValue;
  if (ranges.count > 0) {
    OAWritingTools.select((__bridge void*)self.view, (long)range.location, (long)range.length);
  }
  completion();
}

- (void)writingToolsCoordinator:(NSWritingToolsCoordinator*)writingToolsCoordinator
    requestsRangeInContextWithIdentifierForPoint:(NSPoint)point
                                      completion:(void (^)(NSRange, NSUUID*))completion {
  CGFloat y = self.view.isFlipped ? point.y : NSHeight(self.view.bounds) - point.y;
  long index = OAWritingTools.index_at((__bridge void*)self.view, point.x, y);
  NSUUID* identifier = self.contextIdentifier ?: [NSUUID UUID];
  completion(NSMakeRange(index < 0 ? NSNotFound : (NSUInteger)index, 0), identifier);
}

- (void)writingToolsCoordinator:(NSWritingToolsCoordinator*)writingToolsCoordinator
    requestsBoundingBezierPathsForRange:(NSRange)range
                              inContext:(NSWritingToolsCoordinatorContext*)context
                             completion:(void (^)(NSArray<NSBezierPath*>*))completion {
  completion([self pathsForRange:range underline:NO]);
}

- (void)writingToolsCoordinator:(NSWritingToolsCoordinator*)writingToolsCoordinator
    requestsUnderlinePathsForRange:(NSRange)range
                         inContext:(NSWritingToolsCoordinatorContext*)context
                        completion:(void (^)(NSArray<NSBezierPath*>*))completion {
  completion([self pathsForRange:range underline:YES]);
}

- (void)writingToolsCoordinator:(NSWritingToolsCoordinator*)writingToolsCoordinator
        prepareForTextAnimation:(NSWritingToolsCoordinatorTextAnimation)textAnimation
                       forRange:(NSRange)range
                      inContext:(NSWritingToolsCoordinatorContext*)context
                     completion:(void (^)(void))completion {
  completion();
}

- (void)writingToolsCoordinator:(NSWritingToolsCoordinator*)writingToolsCoordinator
    requestsPreviewForTextAnimation:(NSWritingToolsCoordinatorTextAnimation)textAnimation
                            ofRange:(NSRange)range
                          inContext:(NSWritingToolsCoordinatorContext*)context
                         completion:(void (^)(NSArray<NSTextPreview*>*))completion {
  completion(nil);
}

- (void)writingToolsCoordinator:(NSWritingToolsCoordinator*)writingToolsCoordinator
               requestsPreviewForRect:(NSRect)rect
                            inContext:(NSWritingToolsCoordinatorContext*)context
                           completion:(void (^)(NSTextPreview*))completion {
  completion(nil);
}

- (void)writingToolsCoordinator:(NSWritingToolsCoordinator*)writingToolsCoordinator
            finishTextAnimation:(NSWritingToolsCoordinatorTextAnimation)textAnimation
                       forRange:(NSRange)range
                      inContext:(NSWritingToolsCoordinatorContext*)context
                     completion:(void (^)(void))completion {
  completion();
}

- (void)writingToolsCoordinator:(NSWritingToolsCoordinator*)writingToolsCoordinator
                willChangeToState:(NSWritingToolsCoordinatorState)newState
                       completion:(void (^)(void))completion {
  OAWritingTools.active((__bridge void*)self.view, newState != NSWritingToolsCoordinatorStateInactive);
  completion();
}

@end

/// Sets the shell's answers, once.
void oa_native_writing_tools_callbacks(OAWritingToolsCallbacks callbacks) {
  OAWritingTools = callbacks;
}

/// Gives `view` a Writing Tools coordinator, once; false where Writing Tools is unavailable.
bool oa_native_writing_tools_attach(void* view) {
  if (@available(macOS 15.2, *)) {
    NSView* host = (__bridge NSView*)view;
    if (host.writingToolsCoordinator != nil) {
      return true;
    }
    if (!NSWritingToolsCoordinator.isWritingToolsAvailable || OAWritingTools.text == NULL) {
      return false;
    }
    OAWritingToolsDelegate* delegate = [OAWritingToolsDelegate new];
    delegate.view = host;
    NSWritingToolsCoordinator* coordinator = [[NSWritingToolsCoordinator alloc] initWithDelegate:delegate];
    coordinator.preferredBehavior = NSWritingToolsBehaviorDefault;
    coordinator.preferredResultOptions = NSWritingToolsResultPlainText;
    // The coordinator keeps its delegate weakly: the view keeps it.
    objc_setAssociatedObject(host, &OAWritingToolsKey, delegate, OBJC_ASSOCIATION_RETAIN_NONATOMIC);
    host.writingToolsCoordinator = coordinator;
    return true;
  }
  return false;
}

/// Tells the coordinator on `view` the text changed outside Writing Tools, which ends what it was doing.
void oa_native_writing_tools_text_changed(void* view) {
  if (@available(macOS 15.2, *)) {
    NSView* host = (__bridge NSView*)view;
    NSWritingToolsCoordinator* coordinator = host.writingToolsCoordinator;
    if (coordinator != nil && coordinator.state != NSWritingToolsCoordinatorStateInactive) {
      [coordinator stopWritingTools];
    }
  }
}

static NSMenuItem* OAWritingToolsItem(NSMenu* menu, NSString* title) {
  for (NSMenuItem* item in menu.itemArray) {
    if (item.submenu != nil) {
      NSMenuItem* found = OAWritingToolsItem(item.submenu, title);
      if (found != nil) return found;
    } else if (item.action != NULL && [item.title isEqualToString:title]) {
      return item;
    }
  }
  return nil;
}

/// Runs the app menus' Writing Tools item titled `title` (Show Writing Tools, Proofread, Rewrite…) for the view with
/// the keyboard, as a text view's context menu runs its own; false without such an item.
bool oa_native_writing_tools_perform(const char* title) {
  NSString* wanted = @(title ?: "");
  NSMenuItem* item = OAWritingToolsItem(NSApp.mainMenu, wanted);
  if (item == nil) {
    return [wanted isEqualToString:@"Show Writing Tools"] &&
           [NSApp sendAction:NSSelectorFromString(@"showWritingTools:") to:nil from:nil];
  }
  return [NSApp sendAction:item.action to:item.target from:item];
}
