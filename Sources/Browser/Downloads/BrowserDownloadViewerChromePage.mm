#import "Browser/Downloads/BrowserDownloadViewerChromePage.h"

#import "Browser/ChromeEngine/BrowserChromeEngine.h"
#import "Browser/ChromeEngine/BrowserChromeEngineMain.h"

@interface BrowserDownloadViewerChromePage () <BrowserChromePageDelegate>
@end

@implementation BrowserDownloadViewerChromePage {
  id<BrowserChromePage> _page;
  NSString *_fileURLString;
}

+ (instancetype)pageWithFileURL:(NSURL *)fileURL {
  Class<BrowserChromeEngine> engine = BrowserUsesChromium() ? BrowserChromeEngineClass() : nil;
  if (engine == nil) {
    return nil;
  }
  BrowserDownloadViewerChromePage *viewer = [[self alloc] init];
  // Off the record: the page keeps nothing and runs no extension; it starts blank and then loads the file, as a
  // tab's page does.
  viewer->_page = [engine pageWithURLString:@"about:blank" profilePath:nil ephemeral:YES delegate:viewer];
  if (viewer->_page == nil) {
    return nil;
  }
  [viewer->_page setPageVisible:YES];
  [viewer showFileURL:fileURL];
  return viewer;
}

- (NSView *)view {
  return _page.view;
}

- (void)showFileURL:(NSURL *)fileURL {
  _fileURLString = fileURL.absoluteString;
  [_page loadWithUrlString:_fileURLString];
}

- (void)focus {
  [_page focus];
}

- (void)close {
  id<BrowserChromePage> page = _page;
  _page = nil;
  page.delegate = nil;
  [page.view removeFromSuperview];
  [page close];
}

/// Runs `block` after the engine's callback returns.
- (void)later:(void (^)(void))block {
  dispatch_async(dispatch_get_main_queue(), block);
}

#pragma mark BrowserPeerPageDelegate

- (void)webKitPageDidChangeTitle:(id)page {
}

- (void)webKitPageDidChangeURL:(id)page {
}

- (void)webKitPageDidChangeLoading:(id)page {
}

- (void)webKitPageDidChangeNavigationState:(id)page {
}

- (void)webKitPage:(id)page didChangeFaviconURLString:(NSString *)urlString {
}

- (void)webKitPage:(id)page openURLStringInNewTab:(NSString *)urlString inBackground:(BOOL)inBackground {
  [self openLink:urlString];
}

- (void)webKitPageDidRequestClose:(id)page {
  void (^onClose)(void) = self.onClose;
  [self later:^{
    if (onClose) {
      onClose();
    }
  }];
}

- (void)webKitPage:(id)page
    didChangeMediaAudible:(BOOL)audible
                  playing:(BOOL)playing
                   paused:(BOOL)paused
                    video:(BOOL)video
                    title:(NSString *)title {
}

- (void)webKitPage:(id)page didChangeFullscreen:(BOOL)fullscreen {
}

- (void)webKitPage:(id)page didChangeCaptureVideo:(BOOL)video audio:(BOOL)audio {
}

- (void)webKitPage:(id)page didFindMatch:(BOOL)found {
}

- (void)webKitPageDidBecomeFocused:(id)page {
}

#pragma mark BrowserChromePageDelegate

// Pages the file would open have no place here.
- (void)chromePage:(id)page didOpenPage:(id<BrowserPeerPage>)opened inBackground:(BOOL)inBackground {
  NSString *urlString = opened.urlString;
  [opened close];
  [self openLink:urlString];
}

- (void)chromePage:(id)page
    didFindMatches:(NSInteger)matchCount
     activeOrdinal:(NSInteger)activeMatchOrdinal
       finalUpdate:(BOOL)finalUpdate {
}

- (void)chromePage:(id)page didChangeStatus:(NSString *)status {
}

- (void)chromePage:(id)page renderProcessTerminatedWithErrorCode:(NSInteger)errorCode {
  [self webKitPageDidRequestClose:page];
}

// Escape and Command-W close the viewer, Command-[ and Command-] go through its files, before the page sees them.
- (BOOL)chromePage:(id)page handleKeyEvent:(NSEvent *)event unhandled:(BOOL)unhandled {
  if (unhandled || event.type != NSEventTypeKeyDown) {
    return NO;
  }
  constexpr unsigned short kEscapeKeyCode = 53;
  const NSEventModifierFlags modifiers =
      event.modifierFlags & (NSEventModifierFlagCommand | NSEventModifierFlagControl | NSEventModifierFlagOption |
                             NSEventModifierFlagShift);
  NSString *key = event.charactersIgnoringModifiers.lowercaseString;
  if ((event.keyCode == kEscapeKeyCode && modifiers == 0) ||
      (modifiers == NSEventModifierFlagCommand && [key isEqualToString:@"w"])) {
    [self webKitPageDidRequestClose:page];
    return YES;
  }
  if (modifiers == NSEventModifierFlagCommand && ([key isEqualToString:@"["] || [key isEqualToString:@"]"])) {
    void (^onStep)(NSInteger) = self.onStep;
    const NSInteger offset = [key isEqualToString:@"["] ? -1 : 1;
    [self later:^{
      if (onStep) {
        onStep(offset);
      }
    }];
    return YES;
  }
  return NO;
}

// The file is shown, never saved again: a download the page would start stops.
- (void)chromePage:(id)page didUpdateDownload:(NSDictionary<NSString *, id> *)info {
  NSString *downloadID = [info[@"id"] description];
  if (downloadID.length && [info[@"state"] isEqual:@"inProgress"]) {
    [BrowserChromeEngineClass() cancelDownloadWithID:downloadID];
  }
}

// A file shown in the viewer gets no permission: every prompt is blocked without asking.
- (BOOL)chromePage:(id)page
    requestSitePermissionPrompt:(uint64_t)promptID
                         origin:(NSString *)origin
                          kinds:(NSArray<NSString *> *)kinds
                       decision:(void (^)(NSNumber *_Nullable allowed))decision {
  decision(@NO);
  return YES;
}

- (void)chromePage:(id)page didWithdrawSitePermissionPrompt:(uint64_t)promptID {
}

// The page shows the file and nothing else: a link it follows, or opens elsewhere, goes to a tab.
- (BOOL)chromePage:(id)page handsOverURLString:(NSString *)urlString mainFrame:(BOOL)mainFrame {
  if (!mainFrame || [urlString isEqualToString:@"about:blank"] || [urlString isEqualToString:_fileURLString]) {
    return NO;
  }
  [self openLink:urlString];
  return YES;
}

- (BOOL)chromePage:(id)page
     openURLString:(NSString *)urlString
       disposition:(NSInteger)disposition
       userGesture:(BOOL)userGesture {
  [self openLink:urlString];
  return YES;
}

- (void)openLink:(NSString *)urlString {
  NSURL *url = [NSURL URLWithString:urlString];
  NSString *scheme = url.scheme.lowercaseString;
  if (!([scheme isEqualToString:@"http"] || [scheme isEqualToString:@"https"])) {
    return;
  }
  void (^onOpenLink)(NSString *) = self.onOpenLink;
  [self later:^{
    if (onOpenLink) {
      onOpenLink(urlString);
    }
  }];
}

@end
