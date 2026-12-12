// The bookmark editor: a modal alert asking for a bookmark's name, its address when it has one, and its folder, as
// the Mac app's `BrowserBookmarkEditor` asks.

#import <Cocoa/Cocoa.h>
#import "openarc_native_alert_mac.h"

static NSString* Text(const char* text) {
  return text ? [NSString stringWithUTF8String:text] ?: @"" : @"";
}

static NSArray<NSString*>* Lines(const char* text) {
  NSString* joined = Text(text);
  return joined.length ? [joined componentsSeparatedByString:@"\n"] : @[];
}

/// `labels`: Name, URL, Folder, the bar's own entry, Save and Cancel, one a line. `folders`: one a line. `url` NULL
/// asks for no address. Returns "name\naddress\nchoice" (choice 0 for the bar, n for the nth folder), or NULL when
/// cancelled; the caller frees it.
char* oa_native_bookmark_editor(const char* title,
                                const char* name,
                                const char* url,
                                const char* folders,
                                int selected,
                                const char* labels) {
  NSArray<NSString*>* words = Lines(labels);
  if (words.count < 6) {
    return NULL;
  }
  NSTextField* nameField = [NSTextField textFieldWithString:Text(name)];
  NSTextField* urlField = [NSTextField textFieldWithString:Text(url)];
  NSPopUpButton* destinations = [[NSPopUpButton alloc] initWithFrame:NSZeroRect pullsDown:NO];
  [destinations addItemWithTitle:words[3]];
  for (NSString* folder in Lines(folders)) {
    // Through the menu: the pop-up's own call keeps one item per title, and two folders may share a name.
    [destinations.menu addItemWithTitle:folder action:nil keyEquivalent:@""];
  }
  if (selected > 0 && selected < destinations.numberOfItems) {
    [destinations selectItemAtIndex:selected];
  }
  for (NSTextField* field in @[ nameField, urlField ]) {
    [field.widthAnchor constraintEqualToConstant:280].active = YES;
  }
  NSTextField* (^label)(NSString*) = ^NSTextField*(NSString* text) {
    NSTextField* field = [NSTextField labelWithString:text];
    field.alignment = NSTextAlignmentRight;
    return field;
  };
  NSMutableArray<NSArray<NSView*>*>* rows = [NSMutableArray arrayWithObject:@[ label(words[0]), nameField ]];
  if (url) {
    [rows addObject:@[ label(words[1]), urlField ]];
  }
  [rows addObject:@[ label(words[2]), destinations ]];
  NSGridView* grid = [NSGridView gridViewWithViews:rows];
  grid.rowSpacing = 8;
  [grid columnAtIndex:0].xPlacement = NSGridCellPlacementTrailing;
  grid.frame = (NSRect){NSZeroPoint, grid.fittingSize};

  OAAlert* alert = [[OAAlert alloc] init];
  alert.messageText = Text(title);
  alert.accessoryView = grid;
  [alert addButtonWithTitle:words[4]];
  [alert addCancelButtonWithTitle:words[5]];
  alert.window.initialFirstResponder = nameField;
  if ([alert runModal] != NSAlertFirstButtonReturn) {
    return NULL;
  }
  NSString* answer = [NSString
      stringWithFormat:@"%@\n%@\n%ld",
                       [nameField.stringValue stringByTrimmingCharactersInSet:NSCharacterSet.whitespaceAndNewlineCharacterSet],
                       [urlField.stringValue stringByTrimmingCharactersInSet:NSCharacterSet.whitespaceAndNewlineCharacterSet],
                       (long)destinations.indexOfSelectedItem];
  return strdup(answer.UTF8String);
}

/// Escape anywhere in the window holding `view` goes to `callback` before the page or the window's own view sees it,
/// as the Mac app's folder panels watch the app's keys (`startDismissMonitors`): when it answers true, a panel closed
/// and the key goes no further.
void oa_native_bookmarks_watch_escape(void* view, bool (*callback)(void* context), void* context) {
  NSWindow* window = ((__bridge NSView*)view).window;
  if (!window) {
    return;
  }
  __weak NSWindow* weakWindow = window;
  [NSEvent addLocalMonitorForEventsMatchingMask:NSEventMaskKeyDown
                                        handler:^NSEvent*(NSEvent* event) {
                                          NSWindow* watched = weakWindow;
                                          if (!watched || event.window != watched || event.keyCode != 53) {
                                            return event;
                                          }
                                          return callback(context) ? nil : event;
                                        }];
}
