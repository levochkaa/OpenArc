// The shell's alerts on macOS, drawn as the AppKit interface's `BrowserAlert`: a card shown as a sheet on the
// window (centered and rounded by the system), an optional icon tile, a bold title, a message, an optional field and
// a row of buttons at the trailing edge, the default one showing a Return key and the cancel one an Esc key.
// The API follows NSAlert: buttons are added default first and laid out right to left, and the response of the
// button added n-th is NSAlertFirstButtonReturn + n.

#import <AppKit/AppKit.h>

/// Runs `block` on the main thread from the run loop, outside the main dispatch queue. An alert's `runModal` belongs here:
/// started from a block of that queue it holds the queue until the person answers, and with it pages, downloads and
/// agents.
void OAPerformOnMainRunLoop(void (^block)(void));

@interface OAAlert : NSObject

@property(nonatomic, copy) NSString* messageText;
@property(nonatomic, copy) NSString* informativeText;
/// A picture shown as is, 62 points square.
@property(nonatomic, strong) NSImage* icon;
/// An SF Symbol shown in a rounded tile; ignored when `icon` is set.
@property(nonatomic, copy) NSString* symbolName;
@property(nonatomic, strong) NSView* accessoryView;
@property(nonatomic) BOOL showsSuppressionButton;
@property(nonatomic, readonly) NSButton* suppressionButton;
@property(nonatomic, readonly) NSArray<NSButton*>* buttons;
@property(nonatomic, readonly) NSWindow* window;

/// A field in the alert's look, for `accessoryView`.
+ (NSTextField*)textFieldWithValue:(NSString*)value placeholder:(NSString*)placeholder;

- (NSButton*)addButtonWithTitle:(NSString*)title;
/// The button Escape answers. When added first it keeps the Return key as the safe default.
- (NSButton*)addCancelButtonWithTitle:(NSString*)title;
- (void)beginSheetModalForWindow:(NSWindow*)window completionHandler:(void (^)(NSModalResponse response))handler;
/// A sheet on the key window, or a panel centered on the screen when there is none; waits for a button.
- (NSModalResponse)runModal;

@end
