#import "Browser/BrowserTabController.h"

#import <AVFoundation/AVFoundation.h>
#import <AuthenticationServices/AuthenticationServices.h>
#import <QuartzCore/QuartzCore.h>
#import <Sparkle/Sparkle.h>
#import <UniformTypeIdentifiers/UniformTypeIdentifiers.h>

#import <AVFoundation/AVFoundation.h>
#import <CoreMedia/CoreMedia.h>
#import <WebKit/WebKit.h>

#import "Browser/BrowserPageHistory.h"
#import "Browser/ChromeEngine/BrowserChromeEngine.h"
#import "Browser/ChromeEngine/BrowserChromeEngineMain.h"
#import "Browser/LadybirdEngine/BrowserLadybirdEngine.h"
#import "Browser/LadybirdEngine/BrowserLadybirdEngineMain.h"

#import "OpenArc-Swift.h"
#import "Browser/SwiftBridge.h"

#include <atomic>
#include <cctype>
#include <cmath>
#include <algorithm>
#include <map>
#include <set>
#include <string>
#include <vector>

#include <memory>
#include <mutex>
#include <string>
#include <unordered_set>

@interface SavePageFormatAccessoryController : NSObject

- (instancetype)initWithPanel:(NSSavePanel *)panel baseName:(NSString *)baseName;
- (void)formatDidChange:(NSPopUpButton *)sender;

@end

namespace {

enum class SavePageFormat : NSInteger {
  Complete = 0,
  SingleFile = 1,
  HTMLOnly = 2,
};

std::string ToStdString(NSString *value) {
  if (value.length == 0) {
    return std::string();
  }
  return std::string(value.UTF8String);
}

NSString *ToNSString(const std::string &value) {
  return [[NSString alloc] initWithUTF8String:value.c_str()];
}

NSString *LocalizedBrowserString(NSString *key) {
  return [[NSBundle mainBundle] localizedStringForKey:key value:nil table:nil];
}

NSString *DisplayHostForHost(NSString *host) {
  if (host.length > 4 &&
      [[host substringToIndex:4] caseInsensitiveCompare:@"www."] ==
          NSOrderedSame) {
    return [host substringFromIndex:4];
  }
  return host;
}

NSString *DefaultTitleForURLString(NSString *urlString) {
  NSURL *url = [NSURL URLWithString:urlString];
  NSString *host = url.host;
  if (host.length > 0) {
    return DisplayHostForHost(host);
  }
  return LocalizedBrowserString(@"browser.tab.new");
}

void SetBrowserViewCornerRadius(NSView *browserView, CGFloat radius,
                                CACornerMask corners);

void PresentSavePageError(NSString *message) {
  dispatch_async(dispatch_get_main_queue(), ^{
    [BrowserAlert
        presentWithTitle:LocalizedBrowserString(@"browser.save_page.error.title")
                 message:message
                             ?: LocalizedBrowserString(
                                    @"browser.save_page.error.default")];
  });
}

NSString *SanitizedSavePageBaseName(NSString *value) {
  NSString *fallback = LocalizedBrowserString(@"browser.save_page.default_filename");
  if (value.length == 0) {
    return fallback;
  }

  NSCharacterSet *invalidCharacters =
      [NSCharacterSet characterSetWithCharactersInString:@"/:\\?%*|\"<>"];
  NSString *sanitizedValue =
      [[value componentsSeparatedByCharactersInSet:invalidCharacters]
          componentsJoinedByString:@"-"];
  sanitizedValue = [sanitizedValue
      stringByTrimmingCharactersInSet:[NSCharacterSet
                                          whitespaceAndNewlineCharacterSet]];

  while ([sanitizedValue containsString:@"--"]) {
    sanitizedValue =
        [sanitizedValue stringByReplacingOccurrencesOfString:@"--"
                                                 withString:@"-"];
  }

  return sanitizedValue.length > 0 ? sanitizedValue : fallback;
}

NSString *DefaultExtensionForSavePageFormat(SavePageFormat format) {
  switch (format) {
    case SavePageFormat::Complete:
      return @"html";
    case SavePageFormat::SingleFile:
      return @"mhtml";
    case SavePageFormat::HTMLOnly:
      return @"html";
  }

  return @"html";
}

UTType *ContentTypeForSavePageFormat(SavePageFormat format) {
  switch (format) {
    case SavePageFormat::Complete:
      return UTTypeHTML;
    case SavePageFormat::SingleFile:
      return [UTType typeWithFilenameExtension:@"mhtml"] ?: UTTypeData;
    case SavePageFormat::HTMLOnly:
      return UTTypeHTML;
  }

  return UTTypeData;
}

NSString *SuggestedFileName(NSString *base_name, SavePageFormat format) {
  return [base_name stringByAppendingPathExtension:DefaultExtensionForSavePageFormat(format)];
}

NSURL *NormalizedSaveURL(NSURL *url, SavePageFormat format) {
  if (url == nil) {
    return nil;
  }

  NSString *requiredExtension = DefaultExtensionForSavePageFormat(format);
  NSURL *baseURL = url;
  if (baseURL.pathExtension.length > 0) {
    baseURL = [baseURL URLByDeletingPathExtension];
  }
  return [baseURL URLByAppendingPathExtension:requiredExtension];
}

SavePageFormat SavePageFormatForTag(NSInteger tag) {
  switch (tag) {
    case static_cast<NSInteger>(SavePageFormat::Complete):
      return SavePageFormat::Complete;
    case static_cast<NSInteger>(SavePageFormat::HTMLOnly):
      return SavePageFormat::HTMLOnly;
    case static_cast<NSInteger>(SavePageFormat::SingleFile):
    default:
      return SavePageFormat::SingleFile;
  }
}

void UpdateSavePanelSelection(NSSavePanel *panel,
                              NSString *base_name,
                              SavePageFormat format) {
  if (panel == nil) {
    return;
  }

  panel.nameFieldStringValue = SuggestedFileName(base_name, format);
  panel.allowedContentTypes = @[ ContentTypeForSavePageFormat(format) ];
}

}  // namespace

@implementation SavePageFormatAccessoryController {
  __weak NSSavePanel *_panel;
  NSString *_baseName;
}

- (instancetype)initWithPanel:(NSSavePanel *)panel baseName:(NSString *)baseName {
  self = [super init];
  if (self == nil) {
    return nil;
  }

  _panel = panel;
  _baseName = [baseName copy];
  return self;
}

- (void)formatDidChange:(NSPopUpButton *)sender {
  NSString *currentBaseName =
      _panel.nameFieldStringValue.stringByDeletingPathExtension;
  if (currentBaseName.length == 0) {
    currentBaseName = _baseName;
  }

  UpdateSavePanelSelection(_panel, currentBaseName,
                           SavePageFormatForTag(sender.selectedTag));
}

@end

namespace {

void SyncPageViewFrame(BrowserTabHostView *hostView, NSView *browserView) {
  if (hostView == nil || browserView == nil) {
    return;
  }

  browserView.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
  const NSRect hostBounds = hostView.bounds;
  const NSRect targetFrame =
      NSMakeRect(0, 0, NSWidth(hostBounds), NSHeight(hostBounds));
  browserView.frame = targetFrame;
  // The viewport rounds the outer corners of a single page.
  SetBrowserViewCornerRadius(browserView, 0, 0);
}

// A Split View pane's page rounds its bottom corners; the pane bar above it
// draws the top ones, so pane edges match the outer content corners.
void SetBrowserViewCornerRadius(NSView *browserView, CGFloat radius,
                                CACornerMask corners) {
  if (radius <= 0 && !browserView.wantsLayer) {
    return;
  }
  browserView.wantsLayer = YES;
  CALayer *layer = browserView.layer;
  if (layer.cornerRadius == radius && layer.masksToBounds == (radius > 0) &&
      (radius <= 0 || layer.maskedCorners == corners)) {
    return;
  }
  [CATransaction begin];
  [CATransaction setDisableActions:YES];
  layer.cornerRadius = radius;
  layer.cornerCurve = kCACornerCurveContinuous;
  layer.masksToBounds = radius > 0;
  if (radius > 0) {
    layer.maskedCorners = corners;
  }
  [CATransaction commit];
}

// Visual bottom corners of a layer: MinY is the bottom unless the layer
// renders flipped.
CACornerMask BottomCornersOfLayer(CALayer *layer) {
  return layer.contentsAreFlipped
             ? (kCALayerMinXMaxYCorner | kCALayerMaxXMaxYCorner)
             : (kCALayerMinXMinYCorner | kCALayerMaxXMinYCorner);
}

// A Split View pane is laid out on every host layout, so it must not also
// autoresize to the whole host.
void SyncPageViewPaneFrame(NSView *browserView, NSRect frame) {
  if (browserView == nil) {
    return;
  }
  browserView.autoresizingMask = NSViewNotSizable;
  if (!NSEqualRects(browserView.frame, frame)) {
    browserView.frame = frame;
  }
  browserView.wantsLayer = YES;
  SetBrowserViewCornerRadius(browserView, BrowserSplitPaneLayout.paneCornerRadius,
                             BottomCornersOfLayer(browserView.layer));
}

// A page beside docked Developer Tools takes only its part of the pane; the
// viewport still rounds the outer corners.
void SyncPageViewFrameInRect(NSView *browserView, NSRect frame) {
  if (browserView == nil) {
    return;
  }
  browserView.autoresizingMask = NSViewNotSizable;
  if (!NSEqualRects(browserView.frame, frame)) {
    browserView.frame = frame;
  }
  SetBrowserViewCornerRadius(browserView, 0, 0);
}

// Share of a pane that docked Developer Tools take, kept while the app runs
// and changed by dragging their edge.
constexpr CGFloat kDockedDevToolsDefaultFraction = 0.3235;
CGFloat gDockedDevToolsFraction = kDockedDevToolsDefaultFraction;
// The handle on the tools' inner edge, over their own window so the page's
// scroll bar beside it stays free.
constexpr CGFloat kDockedDevToolsHandleWidth = 5;
constexpr CGFloat kDockedDevToolsMinimumWidth = 240;

// Every docked tools window, whichever browser window holds it.
NSHashTable<NSWindow *> *DockedDevToolsWindows() {
  static NSHashTable<NSWindow *> *windows = [NSHashTable weakObjectsHashTable];
  return windows;
}

// A click in docked tools acts at once, as in one window with the page: the tools take the keyboard before the
// click reaches them, where AppKit would spend it on making their window key.
void WatchDockedDevToolsClicks() {
  static id monitor;
  if (monitor != nil) {
    return;
  }
  monitor = [NSEvent addLocalMonitorForEventsMatchingMask:NSEventMaskLeftMouseDown | NSEventMaskRightMouseDown
                                                  handler:^NSEvent *(NSEvent *event) {
    NSWindow *window = event.window;
    if (window != nil && !window.isKeyWindow && window.parentWindow != nil &&
        [DockedDevToolsWindows() containsObject:window] && window.canBecomeKeyWindow) {
      [window makeKeyWindow];
    }
    return event;
  }];
}

// Docked tools that closed, still on screen for a moment.
NSHashTable<NSWindow *> *ClosedDevToolsWindows() {
  static NSHashTable<NSWindow *> *windows = [NSHashTable weakObjectsHashTable];
  return windows;
}

// A shown window the engine opened Developer Tools in, not docked: the Chrome
// engine's views window of the tools, titled, unlike its bubbles.
BOOL IsUndockedEngineToolsWindow(NSWindow *window) {
  Class engineWindowClass = NSClassFromString(@"NativeWidgetMacNSWindow");
  return window != nil && engineWindowClass != Nil && [window isKindOfClass:engineWindowClass] && window.isVisible &&
         (window.styleMask & NSWindowStyleMaskTitled) &&
         ![DockedDevToolsWindows() containsObject:window] && ![ClosedDevToolsWindows() containsObject:window];
}

CGFloat DockedDevToolsWidth(CGFloat paneWidth) {
  const CGFloat minimum = MIN(kDockedDevToolsMinimumWidth, floor(paneWidth / 2));
  const CGFloat width = round(paneWidth * gDockedDevToolsFraction);
  return MIN(MAX(width, minimum), paneWidth - minimum);
}

// Where docked tools sit in a pane: at its right, bottom or left, as the
// edge menu of the tools chose.
NSRect DockedDevToolsRectInPane(NSRect pane, BOOL flipped) {
  switch (BrowserDevToolsDockMenu.currentSide) {
    case BrowserDevToolsDockSideBottom: {
      const CGFloat height = DockedDevToolsWidth(NSHeight(pane));
      return NSMakeRect(NSMinX(pane), flipped ? NSMaxY(pane) - height : NSMinY(pane), NSWidth(pane), height);
    }
    case BrowserDevToolsDockSideLeft:
      return NSMakeRect(NSMinX(pane), NSMinY(pane), DockedDevToolsWidth(NSWidth(pane)), NSHeight(pane));
    default: {
      const CGFloat width = DockedDevToolsWidth(NSWidth(pane));
      return NSMakeRect(NSMaxX(pane) - width, NSMinY(pane), width, NSHeight(pane));
    }
  }
}

NSRect PageRectBesideDockedDevTools(NSRect pane, BOOL flipped) {
  const NSRect tools = DockedDevToolsRectInPane(pane, flipped);
  switch (BrowserDevToolsDockMenu.currentSide) {
    case BrowserDevToolsDockSideBottom:
      return NSMakeRect(NSMinX(pane), flipped ? NSMinY(pane) : NSMaxY(tools), NSWidth(pane),
                        NSHeight(pane) - NSHeight(tools));
    case BrowserDevToolsDockSideLeft:
      return NSMakeRect(NSMaxX(tools), NSMinY(pane), NSWidth(pane) - NSWidth(tools), NSHeight(pane));
    default:
      return NSMakeRect(NSMinX(pane), NSMinY(pane), NSWidth(pane) - NSWidth(tools), NSHeight(pane));
  }
}

// The layer corner at a visual corner; MinY is the bottom unless the layer
// renders flipped.
CACornerMask LayerCornerAt(CALayer *layer, BOOL top, BOOL right) {
  const BOOL maxY = layer.contentsAreFlipped ? !top : top;
  if (maxY) {
    return right ? kCALayerMaxXMaxYCorner : kCALayerMinXMaxYCorner;
  }
  return right ? kCALayerMaxXMinYCorner : kCALayerMinXMinYCorner;
}

/// Save Page As: the panel with its format menu, then `save` with the chosen file and format. Both Chromium
/// engines save through it.
void PresentSavePagePanel(NSString *suggestedBaseName,
                          NSWindow *window,
                          void (^save)(NSURL *destinationURL, SavePageFormat format)) {
  dispatch_async(dispatch_get_main_queue(), ^{
    SavePageFormat defaultFormat = SavePageFormat::Complete;
    NSSavePanel *panel = [NSSavePanel savePanel];
    panel.title = LocalizedBrowserString(@"browser.save_page.title");
    panel.prompt = LocalizedBrowserString(@"browser.save_page.prompt");
    panel.canCreateDirectories = YES;
    UpdateSavePanelSelection(panel, suggestedBaseName, defaultFormat);

    NSTextField *formatLabel =
        [NSTextField labelWithString:LocalizedBrowserString(@"browser.save_page.format")];
    NSPopUpButton *formatPopup = [[NSPopUpButton alloc] initWithFrame:NSZeroRect pullsDown:NO];
    [formatPopup addItemWithTitle:LocalizedBrowserString(@"browser.save_page.format.complete")];
    [formatPopup addItemWithTitle:LocalizedBrowserString(@"browser.save_page.format.single_file")];
    [formatPopup addItemWithTitle:LocalizedBrowserString(@"browser.save_page.format.html_only")];
    [[formatPopup itemAtIndex:0] setTag:static_cast<NSInteger>(SavePageFormat::Complete)];
    [[formatPopup itemAtIndex:1] setTag:static_cast<NSInteger>(SavePageFormat::SingleFile)];
    [[formatPopup itemAtIndex:2] setTag:static_cast<NSInteger>(SavePageFormat::HTMLOnly)];
    [formatPopup selectItemAtIndex:0];

    SavePageFormatAccessoryController *formatController =
        [[SavePageFormatAccessoryController alloc] initWithPanel:panel
                                                        baseName:suggestedBaseName];
    formatPopup.target = formatController;
    formatPopup.action = @selector(formatDidChange:);

    NSStackView *formatRow = [[NSStackView alloc] init];
    formatRow.translatesAutoresizingMaskIntoConstraints = NO;
    formatRow.orientation = NSUserInterfaceLayoutOrientationHorizontal;
    formatRow.alignment = NSLayoutAttributeFirstBaseline;
    formatRow.spacing = 8;
    [formatRow addArrangedSubview:formatLabel];
    [formatRow addArrangedSubview:formatPopup];

    NSView *accessoryView = [[NSView alloc] initWithFrame:NSMakeRect(0, 0, 320, 28)];
    [accessoryView addSubview:formatRow];
    [NSLayoutConstraint activateConstraints:@[
      [formatRow.centerXAnchor constraintEqualToAnchor:accessoryView.centerXAnchor],
      [formatRow.topAnchor constraintEqualToAnchor:accessoryView.topAnchor],
      [formatRow.bottomAnchor constraintEqualToAnchor:accessoryView.bottomAnchor],
    ]];
    panel.accessoryView = accessoryView;

    void (^completionHandler)(NSModalResponse) = ^(NSModalResponse response) {
      (void)formatController;
      if (response != NSModalResponseOK || panel.URL == nil) {
        return;
      }

      SavePageFormat selectedFormat =
          SavePageFormatForTag(formatPopup.selectedTag);
      NSURL *destinationURL = NormalizedSaveURL(panel.URL, selectedFormat);
      if (destinationURL == nil) {
        PresentSavePageError(
            LocalizedBrowserString(@"browser.save_page.error.invalid_location"));
        return;
      }
      save(destinationURL, selectedFormat);
    };

    NSWindow *sheetWindow = window ?: NSApp.keyWindow;
    if (sheetWindow != nil) {
      [panel beginSheetModalForWindow:sheetWindow completionHandler:completionHandler];
      return;
    }

    completionHandler([panel runModal]);
  });
}

/// The name Save Page As suggests: the page's title, else the last part of its address or its host.
NSString *SavePageSuggestedBaseName(NSString *suggested_name, NSString *urlString) {
  if (suggested_name.length > 0 || urlString.length == 0) {
    return SanitizedSavePageBaseName(suggested_name);
  }
  NSURL *url = [NSURL URLWithString:urlString];
  NSString *candidate = url.lastPathComponent;
  if (candidate.length == 0) {
    candidate = url.host;
  }
  candidate = candidate.stringByRemovingPercentEncoding ?: candidate;
  return SanitizedSavePageBaseName(candidate);
}

/// Save Page As for a Chrome engine page, which saves through Chrome's own Save Page.
void SaveChromePage(id<BrowserChromePage> page, NSString *suggested_name, NSWindow *window) {
  if (![page respondsToSelector:@selector(savePageToPath:format:)]) {
    return;
  }
  PresentSavePagePanel(SavePageSuggestedBaseName(suggested_name, page.urlString), window,
                       ^(NSURL *destinationURL, SavePageFormat format) {
                         if (![page savePageToPath:destinationURL.path format:static_cast<NSInteger>(format)]) {
                           PresentSavePageError(
                               LocalizedBrowserString(@"browser.save_page.error.browser_save_failed"));
                         }
                       });
}

/// Peek cards and small windows show the Chrome engine's pages; WebKit and Ladybird open tabs instead.
BOOL BrowserPeekShowsEngine() {
  return BrowserActivePageEngine() == BrowserEngineChrome && BrowserUsesChromium();
}

// Chrome can deliver a noopener popup to the profile's last focused window.
// Its DevTools openerId still identifies the page that actually opened it.
// Keep only live agent pages, including those in other windows of the profile.
NSMapTable<id<BrowserChromePage>, NSString *> *AgentChromeTargets() {
  static NSMapTable *targets = [NSMapTable weakToStrongObjectsMapTable];
  return targets;
}

void ReadTargetInfo(id<BrowserChromePage> page, void (^done)(NSDictionary *)) {
  [page executeDevToolsMethod:@"Target.getTargetInfo" params:@"{}" completion:^(NSString *answer) {
    NSData *data = [answer dataUsingEncoding:NSUTF8StringEncoding];
    NSDictionary *reply = data ? [NSJSONSerialization JSONObjectWithData:data options:0 error:nil] : nil;
    done(reply[@"targetInfo"]);
  }];
}

/// The tab ID a Peek card's or small window's requests use.
NSString *PeekSitePermissionTabID(int sessionID) {
  return [NSString stringWithFormat:@"peek:%d", sessionID];
}

/// A site permission request waiting for the user: one of the Chrome engine's permission prompts, answered
/// through its decision block.
struct PendingSitePermission {
  std::string tabID;
  void (^chromeDecision)(NSNumber *allowed) = nil;
  uint64_t promptID = 0;
};

/// Chromium's ContentSetting values, as the Chrome engine reports and takes them.
constexpr NSInteger kContentSettingDefault = 0;
constexpr NSInteger kContentSettingAllow = 1;
constexpr NSInteger kContentSettingBlock = 2;
constexpr NSInteger kContentSettingAsk = 3;

/// Chromium content settings the site control center lists, by BrowserSiteSettingKind raw value.
NSArray<NSString *> *SiteSettingKinds() {
  return @[
    @"location", @"notifications", @"clipboard", @"popups", @"sound", @"automaticDownloads", @"midi",
    @"windowManagement", @"localFonts", @"idleDetection", @"autoPictureInPicture"
  ];
}

NSString *SiteSettingValueName(NSInteger value) {
  switch (value) {
    case kContentSettingAllow:
      return @"allow";
    case kContentSettingBlock:
      return @"block";
    case kContentSettingAsk:
      return @"ask";
    default:
      return nil;
  }
}

NSInteger SiteSettingValue(NSString *name) {
  if ([name isEqualToString:@"allow"]) return kContentSettingAllow;
  if ([name isEqualToString:@"block"]) return kContentSettingBlock;
  if ([name isEqualToString:@"ask"]) return kContentSettingAsk;
  return kContentSettingDefault;
}

/// Addresses the app takes from a Chrome engine page: the sign-in callback, a shared page's Add to OpenArc button and
/// an app's link, in that order. YES when the app took the address.
BOOL HandOverChromeEngineURL(NSString *urlString, BOOL mainFrame, NSWindow *window, BOOL *signInCallback,
                             BOOL (^isLive)(void), void (^privatePage)(NSURL *)) {
  NSURLComponents *components = [NSURLComponents componentsWithString:urlString];
  NSString *scheme = components.scheme.lowercaseString;
  if ([scheme isEqualToString:@"openarc-auth"]) {
    if (signInCallback != nullptr) {
      *signInCallback = YES;
    }
    dispatch_async(dispatch_get_main_queue(), ^{
      [NSNotificationCenter.defaultCenter postNotificationName:BrowserSignInEvents.callback
                                                        object:nil
                                                      userInfo:@{BrowserSignInEvents.urlKey : urlString}];
    });
    return YES;
  }
  if ([scheme isEqualToString:@"openarc"] && [components.host.lowercaseString isEqualToString:@"share"]) {
    // Do not route a private or detached page through whichever window is active later.
    if (mainFrame && window && !privatePage) {
      dispatch_async(dispatch_get_main_queue(), ^{
        if (isLive()) {
          [NSNotificationCenter.defaultCenter postNotificationName:BrowserShareLinkEvents.open
                                                            object:window
                                                          userInfo:@{BrowserShareLinkEvents.urlKey : urlString}];
        }
      });
    }
    return YES;
  }
  void (^launch)(void) = [BrowserExternalAppLauncher.shared prepareOpen:urlString inWindow:window privatePage:privatePage];
  if (launch) {
    dispatch_async(dispatch_get_main_queue(), ^{
      if (isLive()) {
        launch();
      }
    });
    return YES;
  }
  return NO;
}

/// A cookie as the Chrome engine's cookie visitor reports it, for the URL loading system: a domain with a leading dot
/// goes to its subdomains too, one without stays with its host. Nil when it lacks a name or a domain.
NSHTTPCookie *ChromiumHTTPCookie(NSDictionary<NSString *, id> *cookie) {
  NSString *name = cookie[@"name"];
  NSString *domain = cookie[@"domain"];
  if (![name isKindOfClass:NSString.class] || ![domain isKindOfClass:NSString.class] || domain.length == 0) {
    return nil;
  }
  NSString *path = [cookie[@"path"] isKindOfClass:NSString.class] && [cookie[@"path"] length] > 0 ? cookie[@"path"]
                                                                                                  : @"/";
  NSMutableDictionary<NSHTTPCookiePropertyKey, id> *properties = [@{
    NSHTTPCookieName : name,
    NSHTTPCookieValue : [cookie[@"value"] isKindOfClass:NSString.class] ? cookie[@"value"] : @"",
    NSHTTPCookieDomain : domain,
    NSHTTPCookiePath : path,
  } mutableCopy];
  if ([cookie[@"secure"] boolValue]) {
    properties[NSHTTPCookieSecure] = @"TRUE";
  }
  if ([cookie[@"hasExpires"] boolValue]) {
    // Microseconds since 1601, Chromium's clock.
    const double seconds = [cookie[@"expires"] doubleValue] / 1e6 - 11644473600.0;
    properties[NSHTTPCookieExpires] = [NSDate dateWithTimeIntervalSince1970:seconds];
  }
  return [NSHTTPCookie cookieWithProperties:properties];
}

/// A page's media, as it last reported it.
struct MediaFrameState {
  bool audible = false;
  bool playing = false;
  bool paused = false;
  bool video = false;
  bool hasPreviousTrack = false;
  bool hasNextTrack = false;
  bool pictureInPicture = false;
  // A call's Media Session handles these, and says whether each is on.
  bool canToggleMicrophone = false;
  bool canToggleCamera = false;
  bool microphoneActive = true;
  bool cameraActive = true;
  std::string title;

  bool operator==(const MediaFrameState &other) const {
    return audible == other.audible && playing == other.playing && paused == other.paused &&
           video == other.video &&
           hasPreviousTrack == other.hasPreviousTrack && hasNextTrack == other.hasNextTrack &&
           pictureInPicture == other.pictureInPicture && canToggleMicrophone == other.canToggleMicrophone &&
           canToggleCamera == other.canToggleCamera && microphoneActive == other.microphoneActive &&
           cameraActive == other.cameraActive && title == other.title;
  }
};

struct TabRecord {
  // Stays visible under the active tab while its video moves to Picture in Picture.
  bool keptVisibleForPictureInPicture = false;
  /// A Chrome engine page's video is in Picture in Picture.
  bool peerPictureInPicture = false;
  // The page's background as last seen on screen, which fills its area after a
  // switch until the page draws again.
  NSColor *pageBackgroundColor = nil;
  BrowserTabEngineCreationState creationState =
      BrowserTabEngineCreationStateCreating;
  std::string latestURL;
  // The page's icon, told again to a window the page moves to.
  std::string faviconURL;
  bool navigationPending = false;
  bool navigationDrainScheduled = false;
  bool initialNavigationEnabled = false;
  bool hasIssuedNavigation = false;
  // A later navigation, even to the same URL, cannot be the tab's first download.
  bool navigatedAgain = false;
  bool isClosing = false;
  // Applied again when the engine attaches, so a mute set early survives.
  bool audioMuted = false;
  // The media state last sent to the delegate.
  MediaFrameState reportedMedia;
  std::string closeRequestID;
  // The page: the Chrome engine's, Ladybird's, or WebKit's (also when WebKit shows a Chromium site for its
  // protected video).
  __strong id<BrowserPeerPage> peerPage = nil;
  // The profile's data path the tab was made with, nil for the window's own.
  __strong NSString *profileCachePath = nil;
  // The address the tab showed in its other engine, which Back returns to.
  std::string engineBackURL;
  // The WebKit page waits with its first load while the site's cookies come
  // over from Chromium.
  bool webKitCookiesPending = false;
  // A page's script opened this WebKit page; it may close it again.
  bool openedByPage = false;
  // Plays the Chromium page's FairPlay audio, once the page asks for it.
  __strong BrowserFairPlayAudioBridge *fairPlayBridge = nil;
  // Plays the Chromium page's protected video over it, once the page asks.
  __strong BrowserProtectedVideoBridge *protectedVideo = nil;
};

NSView *PageViewForRecord(const TabRecord &record) {
  return record.peerPage.view;
}

bool RecordHasPage(const TabRecord &record) {
  return record.peerPage != nil;
}

bool IsWebKitRecord(const TabRecord &record) {
  return [(id)record.peerPage isKindOfClass:BrowserWebKitPage.class];
}

bool IsLadybirdRecord(const TabRecord &record) {
  return [(id)record.peerPage isKindOfClass:NSClassFromString(@"OpenArcLadybirdPage")];
}

/// The engine that draws the record's page; the active engine when it has none yet.
BrowserEngine EngineOfRecordPage(const TabRecord &record) {
  if (record.peerPage == nil) {
    return static_cast<BrowserEngine>(BrowserActivePageEngine());
  }
  if (IsWebKitRecord(record)) {
    return BrowserEngineWebKit;
  }
  return IsLadybirdRecord(record) ? BrowserEngineLadybird : BrowserEngineChrome;
}

// The Chrome engine's (or Ladybird's) page of the record, nil for WebKit pages.
id<BrowserChromePage> ChromePageOfRecord(const TabRecord &record) {
  return record.peerPage != nil && !IsWebKitRecord(record) ? (id<BrowserChromePage>)record.peerPage : nil;
}

// A Chrome engine page whose beforeunload, pagehide or unload handlers run before it closes.
BOOL ChromePageRunsUnloadHandlers(const TabRecord &record) {
  id<BrowserChromePage> page = ChromePageOfRecord(record);
  return [page respondsToSelector:@selector(runsUnloadHandlersOnClose)] && page.runsUnloadHandlersOnClose;
}

// Starts such a page's close; NO when the page closes right away instead.
BOOL CloseChromePageRunningUnloadHandlers(const TabRecord &record) {
  id<BrowserChromePage> page = ChromePageOfRecord(record);
  return [page respondsToSelector:@selector(closeRunningUnloadHandlers)] && [page closeRunningUnloadHandlers];
}

}  // namespace

@interface BrowserTabPageTransfer () {
 @public
  TabRecord _record;
  NSNumber *_mediaVolume;
  BOOL _adopted;
}
@end

@implementation BrowserTabPageTransfer

- (instancetype)initWithRecord:(const TabRecord &)record mediaVolume:(NSNumber *)mediaVolume {
  self = [super init];
  if (self != nil) {
    _record = record;
    _mediaVolume = mediaVolume;
  }
  return self;
}

- (BOOL)canGoBack {
  return _record.peerPage != nil && (PeerPageCanGoBack(_record.peerPage) || !_record.engineBackURL.empty());
}

- (BOOL)canGoForward {
  return _record.peerPage.canGoForward;
}

- (BOOL)isLoading {
  return _record.peerPage.isLoading;
}

- (void)capturePictureWithCompletion:(void (^)(NSData *))completion {
  if (_record.peerPage == nil) {
    completion(nil);
    return;
  }
  [_record.peerPage capturePictureWithCompletion:completion];
}

- (void)dealloc {
  // No window took the page; nothing else holds it, so it closes.
  if (!_adopted && _record.peerPage != nil) {
    id<BrowserPeerPage> page = _record.peerPage;
    dispatch_async(dispatch_get_main_queue(), ^{
      [page close];
    });
  }
}

@end

@interface BrowserTabHostView ()

@property(nonatomic, weak) BrowserTabController *controller;

@end

@class BrowserPeekSession;

@interface BrowserTabController () <BrowserWebKitPageDelegate, BrowserChromePageDelegate>
- (BOOL)shouldMoveNavigationToWebKitFromTabID:(NSString *)tabID toURLString:(NSString *)urlString;
- (void)handleProtectedMediaFailureForTabID:(NSString *)tabID
                                  keySystem:(NSString *)keySystem
                                     reason:(NSString *)reason;
- (void)handleFairPlayMessage:(NSString *)json forTabID:(NSString *)tabID;
- (void)handleProtectedVideoMessage:(NSString *)json data:(nullable NSData *)data forTabID:(NSString *)tabID;
- (void)moveTabWithID:(NSString *)tabID toWebKitWithURLString:(NSString *)urlString;
- (void)copyChromeCookiesOfProfilePath:(nullable NSString *)profilePath
                               domains:(NSArray<NSString *> *)domains
                   toWebKitPageOfTabID:(NSString *)tabID;

- (void)startBrowserCreationForTabID:(NSString *)tabID;
- (void)scheduleNavigationForTabID:(NSString *)tabID;
- (void)drainNavigationForTabID:(NSString *)tabID;
- (BOOL)shouldBlockNavigationFocusForTabID:(NSString *)tabID;
- (void)cancelDialogsForTabID:(NSString *)tabID;
- (void)invalidateCloseRequestForTabID:(NSString *)tabID;
- (void)handlePeekAddressChange:(NSString *)urlString session:(int)sessionID;
- (void)finishPeekSession:(int)sessionID;
- (void)handleBridgeMessage:(NSString *)json
                    channel:(NSString *)channel
                       data:(nullable NSData *)data
                    frameID:(NSString *)frameID
             frameURLString:(NSString *)frameURLString
                  mainFrame:(BOOL)mainFrame
                   forTabID:(NSString *)tabID;
- (BOOL)canOpenTabFromPeekPage:(id)page sessionID:(int)sessionID;
- (nullable id<BrowserChromePage>)chromePageForCredentialTabID:(NSString *)tabID;
- (void)startChromePeekPageForSession:(BrowserPeekSession *)session
                            sessionID:(int)sessionID
                            urlString:(NSString *)urlString;
- (void)adoptOpenedChromePage:(id<BrowserPeerPage>)opened
                  openerTabID:(nullable NSString *)openerID
             profileCachePath:(nullable NSString *)profileCachePath
                 inBackground:(BOOL)inBackground;
- (void)closePeekSession:(int)sessionID;
- (void)closePeekSessionByUser:(int)sessionID;
- (void)closePeekBrowserForSession:(BrowserPeekSession *)session;
- (BOOL)isPeekSessionStandalone:(int)sessionID;
- (BOOL)isPeekSessionEditingAddress:(int)sessionID;
- (void)presentPeekWithURLString:(NSString *)urlString standalone:(BOOL)standalone signIn:(BOOL)signIn;
- (void)presentPeekWithURLString:(NSString *)urlString
                     standalone:(BOOL)standalone
                         signIn:(BOOL)signIn
                      restoring:(nullable BrowserPeekSession *)restored;
- (void)navigatePeekSession:(int)sessionID toURLString:(NSString *)urlString;
- (BOOL)shouldPeekNavigationFromTabID:(NSString *)tabID toURLString:(NSString *)urlString;
- (void)notifyCloseRequestForTabID:(NSString *)tabID
                       requestID:(NSString *)requestID
                         outcome:(BrowserTabCloseRequestOutcome)outcome;
- (void)handleTitleChange:(NSString *)title forTabID:(NSString *)tabID;
- (void)handlePageFullscreen:(BOOL)fullscreen forTabID:(NSString *)tabID;
- (void)captureVideoFrameForTabID:(NSString *)tabID sourceURL:(NSString *)sourceURL save:(BOOL)save;
- (NSString *)openTabWithURLString:(NSString *)urlString fromTabID:(NSString *)openerTabID makeActive:(BOOL)makeActive;
- (void)handleAddressChange:(NSString *)urlString forTabID:(NSString *)tabID;
- (void)handleFaviconURLChange:(nullable NSString *)faviconURLString
                      forTabID:(NSString *)tabID;
- (void)handleLoadingStateChangeForTabID:(NSString *)tabID
                               isLoading:(BOOL)isLoading;
- (void)handleNavigationStateChangeForTabID:(NSString *)tabID
                                  canGoBack:(BOOL)canGoBack
                               canGoForward:(BOOL)canGoForward;
- (void)handleFindResultForTabID:(NSString *)tabID
                       matchCount:(NSInteger)matchCount
               activeMatchOrdinal:(NSInteger)activeMatchOrdinal
                      finalUpdate:(BOOL)finalUpdate;
- (void)syncBrowserFrames;
- (void)expectDevToolsForTabID:(NSString *)tabID;
- (void)updateBrowserVisibility;
- (void)activateShownChromePage;
- (void)updateBrowserVisibilityFocusingActiveTab:(BOOL)focusActive;
- (void)showSuccessorOfClosedActiveTabWithID:(NSString *)tabID;
- (BOOL)showSuccessorBeforeClosingTabWithID:(NSString *)tabID;
- (void)runAfterPageCoverOfTabID:(NSString *)tabID block:(dispatch_block_t)block;
- (NSWindow *)tabWindow;
- (void)handleFocusForTabID:(NSString *)tabID;
- (void)requestSitePermissionForTabID:(NSString *)tabID
                               origin:(NSString *)origin
                                kinds:(NSArray<NSString *> *)kinds
                              pending:(PendingSitePermission)pending;
- (void)dismissSitePermissionPromptWithID:(uint64_t)promptID;
- (void)cancelSitePermissionsForTabID:(NSString *)tabID;
- (void)handleRenderProcessTerminatedForTabID:(NSString *)tabID errorCode:(int)errorCode;
- (void)reportMedia:(const MediaFrameState &)state forTabID:(NSString *)tabID record:(TabRecord &)record;
- (void)notifySitePermissionDismissed:(NSInteger)requestID;

@end

/// One Peek card or small window. The session owns its panel until the page has closed.
@interface BrowserPeekSession : NSObject
@property(nonatomic, strong) BrowserPeekPanel *panel;
@property(nonatomic, copy) NSString *urlString;
/// The address the page was created with; a later one typed before the page
/// attached loads when it does.
@property(nonatomic, copy) NSString *initialURLString;
@property(nonatomic) BOOL closing;
/// A small window rather than a card over a page.
@property(nonatomic) BOOL standalone;
/// The Space that opened the small window, independent of later changes to the Open In menu.
@property(nonatomic, copy, nullable) NSString *sourceSpaceID;
@property(nonatomic) int preparedID;
/// When a small window was last in front.
@property(nonatomic, strong) NSDate *lastUsed;
/// The tab a card was opened on. The card hides while another tab is shown and
/// comes back with its tab; closing the tab closes it.
@property(nonatomic, copy, nullable) NSString *ownerTabID;
/// A card put away because its tab is not the one shown.
@property(nonatomic) BOOL hiddenWithTab;
/// A small window running a web sign-in: it ends at the app's callback, and
/// closing it cancels the sign-in.
@property(nonatomic) BOOL signIn;
/// The Chrome engine's page in the card, and the delegate that reports it to the card.
@property(nonatomic, strong, nullable) id<BrowserChromePage> chromePage;
@property(nonatomic, strong, nullable) id<BrowserChromePageDelegate> chromeDelegate;
/// The profile of the tab the card opened from, for the pages it opens.
@property(nonatomic, copy, nullable) NSString *profileCachePath;
@end

@implementation BrowserPeekSession
@end

@implementation BrowserTabHostView

- (instancetype)initWithFrame:(NSRect)frameRect {
  self = [super initWithFrame:frameRect];
  if (self == nil) {
    return nil;
  }

  self.wantsLayer = YES;
  self.layer.backgroundColor = NSColor.clearColor.CGColor;
  return self;
}

- (void)setFrame:(NSRect)frame {
  NSRect previousFrame = self.frame;
  [super setFrame:frame];

  if (!NSEqualRects(previousFrame, frame)) {
    [self.controller syncBrowserFrames];
  }
}

- (void)setBounds:(NSRect)bounds {
  NSRect previousBounds = self.bounds;
  [super setBounds:bounds];

  if (!NSEqualRects(previousBounds, bounds)) {
    [self.controller syncBrowserFrames];
  }
}

- (void)viewDidMoveToWindow {
  [super viewDidMoveToWindow];
  [self.controller syncBrowserFrames];
}

- (void)layout {
  [super layout];
  [self.controller syncBrowserFrames];
}

@end

// Black border inside the focused Split View pane; the content view draws its
// glow. It stays above the pane views and never takes mouse events, so clicks
// still reach the page.
@interface BrowserSplitFocusRingView : NSView
@end

@implementation BrowserSplitFocusRingView

- (instancetype)initWithFrame:(NSRect)frameRect {
  self = [super initWithFrame:frameRect];
  if (self == nil) {
    return nil;
  }
  self.wantsLayer = YES;
  self.layer.borderWidth = BrowserSplitPaneLayout.focusRingWidth;
  self.layer.cornerRadius = BrowserSplitPaneLayout.focusRingCornerRadius;
  self.layer.borderColor = BrowserSplitPaneLayout.focusRingColor.CGColor;
  [self setAccessibilityElement:NO];
  return self;
}

- (NSView *)hitTest:(NSPoint)point {
  return nil;
}

- (BOOL)wantsUpdateLayer {
  return YES;
}

- (void)updateLayer {
  self.layer.borderColor = BrowserSplitPaneLayout.focusRingColor.CGColor;
}

@end

namespace {
void WatchClickModifiers();
void CenterPageModalWindowsOver(NSView *pageView);
}  // namespace

namespace {
NSArray<NSString *> *DocumentStartScripts(BrowserTabController *controller,
                                          NSString *_Nullable loadStart,
                                          NSString *frameURL,
                                          NSString *documentURL,
                                          BOOL isMainFrame);

/// How a link opens, numbered as Chromium's WindowOpenDisposition, which the Chrome engine reports.
enum WindowOpenDisposition : NSInteger {
  kDispositionUnknown = 0,
  kDispositionCurrentTab = 1,
  kDispositionSingletonTab = 2,
  kDispositionNewForegroundTab = 3,
  kDispositionNewBackgroundTab = 4,
  kDispositionNewPopup = 5,
  kDispositionNewWindow = 6,
};
bool IsOptionCommandClick(NSInteger disposition, bool user_gesture);

/// The menu's "Translate to …" names the person's first language in that language.
NSString *TranslateMenuTitle() {
  NSString *identifier = NSLocale.preferredLanguages.firstObject ?: @"en";
  NSString *code = [NSLocale localeWithLocaleIdentifier:identifier].languageCode ?: @"en";
  NSString *name = [[NSLocale localeWithLocaleIdentifier:code] localizedStringForLanguageCode:code] ?: code;
  return [NSString stringWithFormat:LocalizedBrowserString(@"browser.context.translate_to"), name];
}

/// A Chrome engine page's context menu, as OpenArc lays it out (`chromePage:contextMenuItemsForContext:…`): what is
/// under the pointer (a link, an image or a player, selected text, an editable field, or the page itself) picks the
/// items. Chrome runs the items it has a command for; OpenArc's own come back as commands. Chrome's spelling,
/// extension, AutoFill and page-defined items keep their places. A Peek card (`allowsLinkTargets` NO) opens links
/// in the card and leaves out what needs a tab.
NSArray<NSDictionary<NSString *, id> *> *PageContextMenuItems(NSDictionary<NSString *, id> *context,
                                                               NSArray<NSDictionary<NSString *, id> *> *chromeItems,
                                                               BOOL allowsLinkTargets,
                                                               NSString *_Nullable searchEngineName) {
  NSMutableArray<NSDictionary<NSString *, id> *> *items = [NSMutableArray array];
  void (^chrome)(NSString *, NSString *) = ^(NSString *name, NSString *titleKey) {
    [items addObject:@{@"key" : [@"chrome:" stringByAppendingString:name], @"title" : LocalizedBrowserString(titleKey)}];
  };
  void (^chromeTitled)(NSString *, NSString *) = ^(NSString *name, NSString *title) {
    [items addObject:@{@"key" : [@"chrome:" stringByAppendingString:name], @"title" : title}];
  };
  void (^app)(NSString *, NSString *) = ^(NSString *command, NSString *title) {
    [items addObject:@{@"command" : command, @"title" : title}];
  };
  void (^separate)(void) = ^{
    if (items.count > 0 && ![items.lastObject[@"separator"] boolValue]) {
      [items addObject:@{@"separator" : @YES}];
    }
  };
  // Chrome's own items of a group, where OpenArc's layout puts them.
  void (^group)(NSString *) = ^(NSString *name) {
    for (NSDictionary<NSString *, id> *item in chromeItems) {
      if ([item[@"group"] isEqual:name] && ![item[@"type"] isEqual:@"separator"]) {
        [items addObject:@{@"key" : item[@"key"]}];
      }
    }
  };
  BOOL (^flag)(NSString *) = ^BOOL(NSString *key) {
    return [context[key] boolValue];
  };
  NSString *link = [context[@"link"] isKindOfClass:NSString.class] ? context[@"link"] : @"";
  NSString *mediaType = [context[@"mediaType"] isKindOfClass:NSString.class] ? context[@"mediaType"] : @"";
  const BOOL hasLink = link.length > 0;
  const BOOL hasImage = [mediaType isEqualToString:@"image"];
  const BOOL hasVideo = [mediaType isEqualToString:@"video"];
  const BOOL hasPlayer = hasVideo || [mediaType isEqualToString:@"audio"];
  const BOOL isEditable = flag(@"editable");
  NSString *fullSelection = [context[@"selection"] isKindOfClass:NSString.class] ? context[@"selection"] : @"";
  fullSelection = [fullSelection stringByTrimmingCharactersInSet:NSCharacterSet.whitespaceAndNewlineCharacterSet];
  const BOOL hasSelection = fullSelection.length > 0;
  // The selection, shortened for menu titles.
  NSString *selection =
      fullSelection.length > 40 ? [[fullSelection substringToIndex:40] stringByAppendingString:@"…"] : fullSelection;

  if (hasLink) {
    if (allowsLinkTargets) {
      chrome(@"openLinkNewTab", @"browser.context.open_link_new_tab");
      app(@"openLinkInNewWindow", LocalizedBrowserString(@"browser.context.open_link_new_window"));
      app(@"openLinkInSplitView", LocalizedBrowserString(@"browser.context.open_link_split_view"));
      app(@"openLinkInLittleWindow", LocalizedBrowserString(@"browser.context.open_link_little_window"));
      app(@"openLinkInIncognito", LocalizedBrowserString(@"browser.context.open_link_incognito"));
    } else {
      app(@"openLinkInPeek", LocalizedBrowserString(@"browser.context.open_link_new_tab"));
    }
    separate();
    chrome(@"saveLinkAs", @"browser.context.save_link");
    chrome(@"copyLinkLocation", @"browser.context.copy_link");
  }
  if (hasPlayer) {
    // Loop and Show All Controls first, Picture in Picture after the address items.
    separate();
    if (flag(@"canLoop")) {
      chrome(@"loop", @"browser.context.media_loop");
    }
    if (flag(@"canToggleControls")) {
      chrome(@"controls", @"browser.context.media_controls");
    }
  }
  if (hasImage || hasPlayer) {
    separate();
    chrome(hasImage ? @"openImageNewTab" : @"openMediaNewTab",
           hasImage ? @"browser.context.open_image_new_tab" : @"browser.context.open_media_new_tab");
    if (hasVideo && allowsLinkTargets) {
      chrome(@"saveVideoFrameAs", @"browser.context.save_video_frame");
    }
    chrome(hasImage ? @"saveImageAs" : @"saveMediaAs",
           hasImage ? @"browser.context.save_image" : @"browser.context.save_media");
    if (hasImage && allowsLinkTargets) {
      app(@"captureImage", LocalizedBrowserString(@"browser.context.capture_image"));
    }
    if (hasVideo && allowsLinkTargets) {
      chrome(@"copyVideoFrame", @"browser.context.copy_video_frame");
    }
    if (hasImage) {
      chrome(@"copyImage", @"browser.context.copy_image");
    }
    chrome(hasImage ? @"copyImageLocation" : @"copyMediaLocation",
           hasImage ? @"browser.context.copy_image_address" : @"browser.context.copy_media_address");
    if (hasVideo) {
      chrome(@"pictureInPicture", @"browser.context.picture_in_picture");
    }
    if (hasPlayer && allowsLinkTargets) {
      chrome(@"cast", @"browser.context.cast");
    }
    // Google finds an image by its address, offered when Google is the search engine.
    NSString *source = [context[@"source"] isKindOfClass:NSString.class] ? context[@"source"] : @"";
    if (hasImage && allowsLinkTargets && [source hasPrefix:@"http"] &&
        [searchEngineName isEqualToString:LocalizedBrowserString(@"browser.settings.search_engine.google")]) {
      app(@"searchImage", LocalizedBrowserString(@"browser.context.search_google_for_image"));
    }
  }
  void (^addSearch)(void) = ^{
    if (!allowsLinkTargets) {
      return;
    }
    NSString *title = searchEngineName.length > 0
                          ? [NSString stringWithFormat:LocalizedBrowserString(@"browser.context.search_engine_for_selection"),
                                                       searchEngineName, selection]
                          : [NSString stringWithFormat:LocalizedBrowserString(@"browser.context.search_for_selection"),
                                                       selection];
    app(@"searchForSelection", title);
  };
  // Look Up shows the system's definition, for text outside links.
  const BOOL looksUp = hasSelection && !hasLink && allowsLinkTargets;
  if (looksUp) {
    separate();
    chromeTitled(@"lookUp", [NSString stringWithFormat:LocalizedBrowserString(@"browser.context.look_up"), selection]);
    separate();
  }
  if (isEditable) {
    if (looksUp) {
      addSearch();
    }
    chrome(@"emoji", @"browser.context.emoji_symbols");
    separate();
    group(@"spelling");
    separate();
    chrome(@"undo", @"browser.context.undo");
    chrome(@"redo", @"browser.context.redo");
    separate();
    chrome(@"cut", @"browser.context.cut");
    chrome(@"copy", @"browser.context.copy");
    chrome(@"paste", @"browser.context.paste");
    chrome(@"pasteAndMatchStyle", @"browser.context.paste_match_style");
    chrome(@"selectAll", @"browser.context.select_all");
    separate();
    group(@"autofill");
    if (hasSelection) {
      separate();
      chrome(@"print", @"browser.context.print");
    }
    if (allowsLinkTargets) {
      separate();
      app(@"importPasswords", LocalizedBrowserString(@"browser.context.import_passwords"));
      app(@"languageSettings", LocalizedBrowserString(@"browser.context.language_settings"));
      chrome(@"writingDirection", @"browser.context.writing_direction");
    }
  } else if (hasSelection) {
    // Outside links the search comes first; on a link it follows Copy.
    if (looksUp) {
      addSearch();
    } else {
      separate();
    }
    chrome(@"copy", @"browser.context.copy");
    if (allowsLinkTargets) {
      app(@"copyLinkToHighlight", LocalizedBrowserString(@"browser.context.copy_link_to_highlight"));
      app(@"highlightSelection", LocalizedBrowserString(@"browser.context.highlight"));
    }
    if (!looksUp) {
      addSearch();
    }
  }
  if (!hasLink && !hasImage && !hasPlayer && !hasSelection && !isEditable) {
    // Back and Forward stay dimmed where the page has nowhere to go.
    chrome(@"back", @"browser.context.back");
    chrome(@"forward", @"browser.context.forward");
    chrome(@"reload", @"browser.context.reload");
    separate();
    if (allowsLinkTargets) {
      app(@"savePage", LocalizedBrowserString(@"browser.context.save_page"));
    }
    chrome(@"print", @"browser.context.print");
    if (allowsLinkTargets) {
      // Chrome's Cast dialog, which plays the page on a device nearby.
      chrome(@"cast", @"browser.context.cast");
      app(@"translatePage", TranslateMenuTitle());
    }
  } else if (hasSelection && !isEditable) {
    chrome(@"print", @"browser.context.print");
  }
  // What the page and extensions add.
  separate();
  group(@"custom");
  separate();
  group(@"extension");
  separate();
  if (!hasLink && !hasImage && !hasPlayer && !hasSelection && !isEditable && allowsLinkTargets) {
    // Page Source and Inspect sit together.
    app(@"viewSource", LocalizedBrowserString(@"browser.context.view_source"));
  }
  chrome(@"inspect", @"browser.context.inspect");
  if (hasSelection) {
    separate();
    chrome(@"speech", @"browser.context.speech");
  }
  return items;
}
}  // namespace

/// A Peek card's or small window's page on the Chrome engine reports to its card: its address, title, history, status line and find results go to the panel, links and popups it opens
/// become tabs, and its prompts ask as the tab "peek:<session>".
@interface BrowserPeekChromePageDelegate : NSObject <BrowserChromePageDelegate>
- (instancetype)initWithController:(BrowserTabController *)controller sessionID:(int)sessionID;
@end

@implementation BrowserPeekChromePageDelegate {
  __weak BrowserTabController *_controller;
  int _sessionID;
  NSString *_contextMenuLink;
}

/// The page left the card for a page in another profile: what it still reports goes nowhere.
- (void)retire {
  _controller = nil;
}

- (instancetype)initWithController:(BrowserTabController *)controller sessionID:(int)sessionID {
  if ((self = [super init])) {
    _controller = controller;
    _sessionID = sessionID;
  }
  return self;
}

- (BrowserPeekPanel *)panel {
  return [_controller peekPanelForSessionID:_sessionID];
}

- (NSWindow *)chromePageActivationWindow:(id)page {
  BrowserPeekPanel *panel = self.panel;
  if (panel == nil || [(id<BrowserChromePage>)page view].window != panel) {
    return nil;
  }
  return [panel chromeActivationWindowForOwner:[_controller tabWindow]];
}

/// Closes the card after the engine's callback returns.
- (void)closeLater {
  __weak BrowserTabController *controller = _controller;
  const int sessionID = _sessionID;
  dispatch_async(dispatch_get_main_queue(), ^{
    [controller closePeekSession:sessionID];
  });
}

- (void)webKitPageDidChangeTitle:(id<BrowserPeerPage>)page {
  self.panel.title = page.title ?: @"";
}

- (void)webKitPageDidChangeURL:(id<BrowserPeerPage>)page {
  [_controller handlePeekAddressChange:[BrowserChromeEngineInternalURLs displayURLStringFor:page.urlString]
                               session:_sessionID];
}

- (void)webKitPageDidChangeLoading:(id)page {
  // A profile opened asynchronously had no WebContents when the card first appeared.
  id<BrowserChromePage> chromePage = page;
  if (chromePage.isLoading && [self chromePageActivationWindow:page] != nil) {
    [chromePage setPageVisible:YES];
  }
}

- (void)webKitPageDidChangeNavigationState:(id<BrowserPeerPage>)page {
  BrowserPeekPanel *panel = self.panel;
  panel.canGoBack = page.canGoBack;
  panel.canGoForward = page.canGoForward;
}

- (void)webKitPage:(id)page didChangeFaviconURLString:(NSString *)urlString {
}

- (void)webKitPage:(id)page openURLStringInNewTab:(NSString *)urlString inBackground:(BOOL)inBackground {
  BrowserTabController *controller = _controller;
  if ([controller canOpenTabFromPeekPage:page sessionID:_sessionID]) {
    [controller createTabWithURLString:urlString makeActive:!inBackground];
  }
}

- (void)webKitPageDidRequestClose:(id)page {
  [self closeLater];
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

- (void)chromePage:(id)page didOpenPage:(id<BrowserPeerPage>)opened inBackground:(BOOL)inBackground {
  BrowserTabController *controller = _controller;
  if (![controller canOpenTabFromPeekPage:page sessionID:_sessionID]) {
    [opened close];
    return;
  }
  [controller adoptOpenedChromePage:opened
                        openerTabID:nil
                   profileCachePath:controller.profileCachePathForNewTabs
                       inBackground:inBackground];
}

- (void)chromePage:(id)page
    didFindMatches:(NSInteger)matchCount
     activeOrdinal:(NSInteger)activeMatchOrdinal
       finalUpdate:(BOOL)finalUpdate {
  [self.panel updateFindResultWithCount:matchCount activeOrdinal:activeMatchOrdinal finalUpdate:finalUpdate];
}

- (void)chromePage:(id)page didChangeStatus:(NSString *)status {
  [self.panel updateLinkStatus:status];
}

// A crashed page would leave an empty card.
- (void)chromePage:(id)page renderProcessTerminatedWithErrorCode:(NSInteger)errorCode {
  [self closeLater];
}

// Escape closes a Peek card; the small window leaves it to the page. Keys the page leaves alone go to the menus.
- (BOOL)chromePage:(id)page handleKeyEvent:(NSEvent *)event unhandled:(BOOL)unhandled {
  constexpr unsigned short kEscapeKeyCode = 53;
  if (unhandled || event.type != NSEventTypeKeyDown || event.keyCode != kEscapeKeyCode ||
      [_controller isPeekSessionStandalone:_sessionID]) {
    return NO;
  }
  __weak BrowserTabController *controller = _controller;
  const int sessionID = _sessionID;
  dispatch_async(dispatch_get_main_queue(), ^{
    [controller closePeekSessionByUser:sessionID];
  });
  return YES;
}

- (void)chromePage:(id)page didUpdateDownload:(NSDictionary<NSString *, id> *)info {
  [_controller chromePage:page didUpdateDownload:info];
}

- (BrowserPrivateDownloadHandler)privateDownloadHandler {
  return _controller.privateDownloadHandler;
}

- (BOOL)chromePage:(id)page
    requestSitePermissionPrompt:(uint64_t)promptID
                         origin:(NSString *)origin
                          kinds:(NSArray<NSString *> *)kinds
                       decision:(void (^)(NSNumber *_Nullable))decision {
  BrowserTabController *controller = _controller;
  if (kinds.count == 0) {
    return NO;
  }
  if (controller == nil || self.panel == nil) {
    // The page can still ask during the close animation. Dismiss without recording a decision.
    decision(nil);
    return YES;
  }
  PendingSitePermission pending;
  pending.chromeDecision = decision;
  pending.promptID = promptID;
  [controller requestSitePermissionForTabID:PeekSitePermissionTabID(_sessionID)
                                     origin:origin
                                      kinds:kinds
                                    pending:pending];
  return YES;
}

- (void)chromePage:(id)page didWithdrawSitePermissionPrompt:(uint64_t)promptID {
  [_controller dismissSitePermissionPromptWithID:promptID];
}

// Passwords ask as the tab "peek-<session>".
- (void)chromePage:(id)page didFindPasswordFormInFrame:(NSString *)frameID urlString:(NSString *)urlString {
  BrowserTabController *controller = _controller;
  id<BrowserTabControllerDelegate> delegate = controller.delegate;
  if ([delegate respondsToSelector:@selector(browserTabController:didFindPasswordFormInTabWithID:frameID:urlString:)]) {
    [delegate browserTabController:controller
        didFindPasswordFormInTabWithID:[NSString stringWithFormat:@"peek-%d", _sessionID]
                               frameID:frameID
                             urlString:urlString];
  }
}

- (void)chromePage:(id)page
    didSubmitPasswordWithURLString:(NSString *)urlString
                          username:(NSString *)username
                          password:(NSString *)password {
  BrowserTabController *controller = _controller;
  id<BrowserTabControllerDelegate> delegate = controller.delegate;
  if ([delegate respondsToSelector:@selector(browserTabController:didSubmitPasswordInTabWithID:urlString:username:password:)]) {
    [delegate browserTabController:controller
        didSubmitPasswordInTabWithID:[NSString stringWithFormat:@"peek-%d", _sessionID]
                           urlString:urlString
                            username:username
                            password:password];
  }
}

// Address and card forms ask as the tab "peek-<session>"; the bridges play in tabs.
- (void)chromePage:(id)page
    didReceiveBridgeMessage:(NSString *)json
                    channel:(NSString *)channel
                       data:(nullable NSData *)data
                    frameID:(NSString *)frameID
             frameURLString:(NSString *)frameURLString
                  mainFrame:(BOOL)mainFrame {
  if (![channel isEqualToString:@"forms"]) {
    return;
  }
  [_controller handleBridgeMessage:json
                           channel:channel
                              data:data
                           frameID:frameID
                    frameURLString:frameURLString
                         mainFrame:mainFrame
                          forTabID:[NSString stringWithFormat:@"peek-%d", _sessionID]];
}

// A sign-in in a small window ends at the app's callback, which closes it.
- (BOOL)chromePage:(id)page handsOverURLString:(NSString *)urlString mainFrame:(BOOL)mainFrame {
  BOOL signInCallback = NO;
  __weak BrowserTabController *owner = _controller;
  const int sessionID = _sessionID;
  BOOL (^isLive)(void) = ^BOOL {
    return [owner canOpenTabFromPeekPage:page sessionID:sessionID];
  };
  void (^privatePage)(NSURL *) = nil;
  if (owner.usesEphemeralRequestContext) {
    privatePage = ^(NSURL *target) {
      [owner createTabWithURLString:target.absoluteString makeActive:YES];
    };
  }
  if (!HandOverChromeEngineURL(urlString, mainFrame, self.panel, &signInCallback, isLive, privatePage)) {
    return NO;
  }
  if (signInCallback) {
    [self closeLater];
  }
  return YES;
}

- (NSArray<NSString *> *)chromePage:(id)page
    scriptsForDocumentInFrameWithURLString:(NSString *)frameURLString
                         documentURLString:(NSString *)documentURLString
                                 mainFrame:(BOOL)mainFrame {
  BrowserTabController *controller = _controller;
  if (controller == nil) {
    return @[];
  }
  if (mainFrame) {
    [[controller peekPanelForSessionID:_sessionID] revealPage];
  }
  return DocumentStartScripts(controller, nil, frameURLString, documentURLString, mainFrame);
}

- (NSArray<NSDictionary<NSString *, id> *> *)chromePage:(id)page
                            contextMenuItemsForContext:(NSDictionary<NSString *, id> *)context
                                           chromeItems:(NSArray<NSDictionary<NSString *, id> *> *)chromeItems {
  _contextMenuLink = [context[@"link"] isKindOfClass:NSString.class] ? context[@"link"] : @"";
  return BrowserPageMenuForHistory(page, PageContextMenuItems(context, chromeItems, NO, nil));
}

// A link opened from a card's menu opens in a card of its own.
- (void)chromePage:(id)page performContextMenuCommand:(NSString *)command {
  if ([command isEqualToString:@"openLinkInPeek"] && _contextMenuLink.length > 0) {
    [_controller showPeekWithURLString:_contextMenuLink];
  }
}

@end

@implementation BrowserTabController {
  // What was under the pointer when a page's context menu last opened, for the menu's own commands.
  NSDictionary<NSString *, id> *_contextMenuContext;
  NSMutableDictionary<NSString *, NSNumber *> *_mediaVolumes;
  __weak BrowserTabHostView *_hostView;
  std::map<std::string, TabRecord> _tabRecords;
  NSTimer *_smallWindowSweepTimer;
  NSString *_activeTabID;
  // The tab whose page is in fullscreen through the Fullscreen API.
  NSString *_pageFullscreenTabID;
  // The tab a web sign-in runs in where no small window can show it (Ladybird), until its callback or its close.
  NSString *_signInTabID;
  // Developer Tools shown beside a tab's page, by tab: their own window made a
  // borderless child of this one.
  NSMutableDictionary<NSString *, NSWindow *> *_dockedDevTools;
  NSMutableDictionary<NSString *, NSArray *> *_dockedDevToolsObservers;
  NSMutableDictionary<NSString *, BrowserSplitDividerView *> *_dockedDevToolsHandles;
  // Lays the tools out again when their edge menu docks them to another side.
  id _dockSideObserver;
  NSString *_pendingDevToolsTabID;
  NSSet<NSWindow *> *_windowsBeforeDevTools;
  NSUInteger _devToolsRequest;
  // Tools windows the engine opened without a request, waiting for the title that names their page.
  NSHashTable<NSWindow *> *_unrequestedDevTools;
  NSArray<NSString *> *_visibleLayoutTabIDs;
  NSSet<NSString *> *_developerPaneTabIDs;
  BOOL _visibleLayoutVertical;
  NSArray<NSNumber *> *_visibleLayoutFractions;
  BrowserSplitFocusRingView *_splitFocusRing;
  NSMutableArray<BrowserSplitDividerView *> *_splitDividers;
  BOOL _splitDividerMoved;
  NSArray<NSString *> *_reportedSplitPaneTabIDs;
  NSArray<NSValue *> *_reportedSplitPaneFrames;
  NSMutableDictionary<NSNumber *, BrowserPeekSession *> *_peekSessions;
  NSMutableDictionary<NSString *, BrowserScreenSharePicker *> *_screenSharePickers;
  NSSet<NSString *> *_warmTabIDs;
  NSSet<NSString *> *_agentTabIDs;
  // The shown tab closed and the model has not picked the next one yet: the other Spaces' pages kept drawn
  // below it stay hidden, so none of them flashes in its place.
  BOOL _activeTabClosedAwaitingSelection;
  // Closes waiting for their page to stop covering the tab shown in its place.
  NSMutableArray<dispatch_block_t> *_afterPageCoverBlocks;
  // Tabs being closed and the tab shown in their place before the close went through; a cancelled close shows the
  // tab again.
  NSMutableDictionary<NSString *, NSString *> *_successorsShownBeforeClose;
  BrowserPageBackdrop *_pageBackdrop;
  // The page kept on top of the shown one until that page draws, the page it
  // covers, and the page last shown alone.
  BrowserPageFrameWatcher *_pageFrameWatcher;
  std::string _pageCoverKey;
  std::string _pageCoverIncomingKey;
  std::string _shownPageKey;
  // The cover while it goes transparent before it is hidden.
  __weak NSView *_fadingPageCover;
  int _nextPeekSessionID;
  int _peekCardSessionID;
  NSDictionary<NSString *, NSString *> *_reportedPeekPages;
  std::map<int, PendingSitePermission> _sitePermissions;
  int _nextSitePermissionID;
  // WebKit pages keep their data with the controller's profile, or none.
  NSString *_profileCachePath;
  // WebKit can finish after its weak reference to the page has gone away.
  NSMutableDictionary<NSString *, NSString *> *_webKitDownloadProfiles;
  BOOL _usesEphemeralRequestContext;
  id _enginePolicyObserver;
  id _activeEngineObserver;
  id _focusRingPreferenceObserver;
  // Offers the page whose protected video Chromium refused in WebKit.
  BrowserProtectedVideoPromptView *_protectedVideoPrompt;
  NSString *_protectedVideoPromptTabID;
  NSString *_protectedVideoPromptSite;
}

- (instancetype)initWithHostView:(BrowserTabHostView *)hostView {
  return [self initWithHostView:hostView
    usesEphemeralRequestContext:NO
                profileCachePath:nil];
}

- (instancetype)initWithHostView:(BrowserTabHostView *)hostView
    usesEphemeralRequestContext:(BOOL)usesEphemeralRequestContext
                profileCachePath:(NSString *)profileCachePath {
  self = [super init];
  if (self == nil) {
    return nil;
  }
  WatchClickModifiers();

  _hostView = hostView;
  _hostView.controller = self;
  _pageBackdrop = [[BrowserPageBackdrop alloc] init];
  _pageFrameWatcher = [[BrowserPageFrameWatcher alloc] init];
  _profileCachePath = [profileCachePath copy];
  _usesEphemeralRequestContext = usesEphemeralRequestContext;
  __weak BrowserTabController *weakSelf = self;
  _enginePolicyObserver = [NSNotificationCenter.defaultCenter
      addObserverForName:BrowserPageEnginePolicy.didChangeNotification
                  object:nil
                   queue:NSOperationQueue.mainQueue
              usingBlock:^(NSNotification *) {
                [weakSelf reapplyEnginePolicy];
              }];
  _activeEngineObserver = [NSNotificationCenter.defaultCenter
      addObserverForName:BrowserEngineChoice.activeEngineDidChangeNotification
                  object:nil
                   queue:NSOperationQueue.mainQueue
              usingBlock:^(NSNotification *) {
                [weakSelf moveTabsToActiveEngine];
              }];
  _focusRingPreferenceObserver = [NSNotificationCenter.defaultCenter
      addObserverForName:BrowserSplitPaneLayout.focusRingPreferenceDidChange
                  object:nil
                   queue:NSOperationQueue.mainQueue
              usingBlock:^(NSNotification *) {
                [weakSelf syncBrowserFrames];
              }];
  CenterPageModalWindowsOver(hostView);
  [self watchUnrequestedDevTools];
  return self;
}

- (NSString *)createTabWithURLString:(NSString *)urlString makeActive:(BOOL)makeActive {
  NSString *resolvedURLString =
      urlString.length > 0 ? [urlString copy] : @"about:blank";
  NSString *tabID = NSUUID.UUID.UUIDString;
  std::string tabKey = ToStdString(tabID);

  TabRecord record;
  record.profileCachePath = [self.profileCachePathForNewTabs copy];
  record.latestURL = ToStdString(resolvedURLString);
  record.navigationPending = true;
  _tabRecords[tabKey] = record;

  BOOL isActive = makeActive || _activeTabID == nil;
  if (isActive) {
    _activeTabID = [tabID copy];
  }

  [self.delegate browserTabController:self
                      didCreateTabWithID:tabID
                                   title:DefaultTitleForURLString(resolvedURLString)
                               urlString:resolvedURLString
                                isActive:isActive];

  if ([self engineForURLString:resolvedURLString] == BrowserPageEngineWebKit) {
    [self startWebKitPageForTabID:tabID page:nil];
  } else {
    [self startChromePageForTabID:tabID page:nil];
  }
  return tabID;
}

#pragma mark - WebKit pages

- (BrowserPageEngine)engineForURLString:(NSString *)urlString {
  // Without Chromium, every page is a WebKit page, whatever its address.
  if (BrowserUsesWebKitEngine()) {
    return BrowserPageEngineWebKit;
  }
  if (!self.webKitPagesEnabled || _autoResizesPages ||
      !([urlString hasPrefix:@"https://"] || [urlString hasPrefix:@"http://"])) {
    return BrowserPageEngineChromium;
  }
  return [BrowserPageEnginePolicy engineForURLString:urlString];
}

/// After a setting or a site's rule changed, each page moves to the engine it now
/// opens in, at the address it shows.
- (void)reapplyEnginePolicy {
  std::vector<std::pair<std::string, BrowserPageEngine>> moves;
  for (auto &entry : _tabRecords) {
    TabRecord &record = entry.second;
    if (record.isClosing || record.creationState != BrowserTabEngineCreationStateReady || !RecordHasPage(record) ||
        !record.hasIssuedNavigation) {
      continue;
    }
    NSString *urlString = record.peerPage.urlString;
    if (!([urlString hasPrefix:@"https://"] || [urlString hasPrefix:@"http://"])) {
      continue;
    }
    const BrowserPageEngine engine = [self engineForURLString:urlString];
    if (![self record:record showsEngine:engine]) {
      record.latestURL = ToStdString(urlString);
      moves.emplace_back(entry.first, engine);
    }
  }
  for (const auto &move : moves) {
    [self switchTabWithID:ToNSString(move.first) toEngine:move.second];
  }
}

/// The engine setting moved the app to another engine: every page that the old engine draws opens again on the
/// new one at the address it shows, whatever the address. Tabs without a page get one there when they wake.
- (void)moveTabsToActiveEngine {
  std::vector<std::pair<std::string, BrowserPageEngine>> moves;
  for (auto &entry : _tabRecords) {
    TabRecord &record = entry.second;
    if (record.isClosing || !RecordHasPage(record)) {
      continue;
    }
    NSString *urlString = record.peerPage.urlString ?: @"";
    if (urlString.length == 0 || [urlString isEqualToString:@"about:blank"]) {
      urlString = ToNSString(record.latestURL);
    }
    const BrowserPageEngine engine = [self engineForURLString:urlString];
    if (![self record:record showsEngine:engine]) {
      if (urlString.length > 0) {
        record.latestURL = ToStdString(urlString);
      }
      moves.emplace_back(entry.first, engine);
    }
  }
  for (const auto &move : moves) {
    [self switchTabWithID:ToNSString(move.first) toEngine:move.second];
  }
}

/// The record's page is drawn where `engine` opens it: WebKit, or the active engine for the other pages.
- (BOOL)record:(const TabRecord &)record showsEngine:(BrowserPageEngine)engine {
  if (engine == BrowserPageEngineWebKit) {
    return IsWebKitRecord(record);
  }
  return !IsWebKitRecord(record) && EngineOfRecordPage(record) == BrowserActivePageEngine();
}

- (BrowserPageEngine)engineOfRecord:(const TabRecord &)record {
  return IsWebKitRecord(record) ? BrowserPageEngineWebKit : BrowserPageEngineChromium;
}

- (nullable NSString *)tabIDForWebKitPage:(id)page {
  for (const auto &entry : _tabRecords) {
    if (entry.second.peerPage == page) {
      return ToNSString(entry.first);
    }
  }
  return nil;
}

/// Shows the tab's page in WebKit: a new page, or one WebKit made for a window
/// another page opened. Like a Chromium page, it becomes ready a turn later, and
/// the first app navigation waits for the model to acknowledge that.
- (void)startWebKitPageForTabID:(NSString *)tabID page:(nullable BrowserWebKitPage *)existingPage {
  auto it = _tabRecords.find(ToStdString(tabID));
  if (it == _tabRecords.end() || it->second.isClosing) {
    return;
  }
  BrowserWebKitPage *page = existingPage;
  if (page == nil) {
    NSString *profilePath = it->second.profileCachePath ?: _profileCachePath;
    page = [[BrowserWebKitPage alloc] initWithProfileKey:profilePath ephemeral:_usesEphemeralRequestContext];
  }
  page.delegate = self;
  [self startPeerPage:(id<BrowserPeerPage>)page forTabID:tabID];
}

/// Shows the tab's page on the Chrome engine or on Ladybird: a new page, or one a page's link or script opened.
- (void)startChromePageForTabID:(NSString *)tabID page:(nullable id<BrowserChromePage>)existingPage {
  auto it = _tabRecords.find(ToStdString(tabID));
  if (it == _tabRecords.end() || it->second.isClosing) {
    return;
  }
  id<BrowserChromePage> page = existingPage;
  if (page == nil) {
    NSString *profilePath = it->second.profileCachePath ?: _profileCachePath;
    page = BrowserUsesLadybirdEngine() ? [BrowserLadybirdEngineClass() pageWithURLString:@""
                                                                           profilePath:profilePath
                                                                             ephemeral:_usesEphemeralRequestContext
                                                                              delegate:self]
                                       : [BrowserChromeEngineClass() pageWithURLString:@""
                                                                           profilePath:profilePath
                                                                             ephemeral:_usesEphemeralRequestContext
                                                                              delegate:self];
  }
  if (page == nil) {
    it->second.creationState = BrowserTabEngineCreationStateFailed;
    [self.delegate browserTabController:self
         didChangeCreationStateForTabWithID:tabID
                                     state:BrowserTabEngineCreationStateFailed];
    return;
  }
  page.delegate = self;
  // A popup's page sizes itself to its content.
  if (_autoResizesPages && [page respondsToSelector:@selector(setAutoResizeMinSize:maxSize:)]) {
    [page setAutoResizeMinSize:NSMakeSize(25, 25) maxSize:NSMakeSize(800, 600)];
  }
  [self startPeerPage:page forTabID:tabID];
}

/// A page joins the tab: it becomes ready a turn later, and the first app navigation waits for the model to
/// acknowledge that.
- (void)startPeerPage:(id<BrowserPeerPage>)page forTabID:(NSString *)tabID {
  auto it = _tabRecords.find(ToStdString(tabID));
  if (it == _tabRecords.end() || it->second.isClosing) {
    return;
  }
  it->second.peerPage = page;
  if ([_agentTabIDs containsObject:tabID]) {
    [self trackAgentPageForTabID:tabID];
  }
  it->second.creationState = BrowserTabEngineCreationStateCreating;
  [self.delegate browserTabController:self
       didChangeCreationStateForTabWithID:tabID
                                   state:BrowserTabEngineCreationStateCreating];
  NSView *view = page.view;
  BrowserTabHostView *hostView = _hostView;
  if (hostView != nil) {
    view.hidden = YES;
    [hostView addSubview:view positioned:NSWindowBelow relativeTo:nil];
    SyncPageViewFrame(hostView, view);
  }
  __weak BrowserTabController *weakSelf = self;
  dispatch_async(dispatch_get_main_queue(), ^{
    [weakSelf finishStartingWebKitPage:page forTabID:tabID];
  });
}

- (void)finishStartingWebKitPage:(id<BrowserPeerPage>)page forTabID:(NSString *)tabID {
  auto it = _tabRecords.find(ToStdString(tabID));
  if (it == _tabRecords.end() || it->second.peerPage != page ||
      it->second.creationState != BrowserTabEngineCreationStateCreating) {
    return;
  }
  it->second.creationState = BrowserTabEngineCreationStateReady;
  if (it->second.audioMuted) {
    [page setAudioMuted:YES];
  }
  NSNumber *volume = _mediaVolumes[tabID];
  if (volume != nil) {
    [page setMediaVolume:volume.doubleValue];
  }
  [self.delegate browserTabController:self
       didChangeCreationStateForTabWithID:tabID
                                   state:BrowserTabEngineCreationStateReady];
  [self reportNavigationStateForTabID:tabID];
  [self updateBrowserVisibilityFocusingActiveTab:[_activeTabID isEqualToString:tabID]];
}

/// Takes the tab's page out of its engine for good, so the other engine can show
/// the tab. Its late events reach no tab.
- (void)retirePageForTabID:(NSString *)tabID record:(TabRecord &)record {
  [_screenSharePickers[tabID] cancel];
  [self stopFairPlayForRecord:record];
  if ([_protectedVideoPromptTabID isEqualToString:tabID]) {
    [self dismissProtectedVideoPrompt];
  }
  [self cancelSitePermissionsForTabID:tabID];
  [self closePeekSessionsOwnedByTabID:tabID];
  [self forgetPageFullscreenForTabID:tabID];
  [self reportMedia:MediaFrameState() forTabID:tabID record:record];
  id<BrowserTabControllerDelegate> delegate = self.delegate;
  if ([delegate respondsToSelector:@selector(browserTabController:didChangeCaptureForTabWithID:video:audio:)]) {
    [delegate browserTabController:self didChangeCaptureForTabWithID:tabID video:NO audio:NO];
  }
  if ([delegate respondsToSelector:@selector(browserTabController:didChangeTabShareForTabWithID:sharedTabID:)]) {
    [delegate browserTabController:self didChangeTabShareForTabWithID:tabID sharedTabID:nil];
  }
  record.keptVisibleForPictureInPicture = false;
  if (record.peerPage != nil) {
    id<BrowserPeerPage> page = record.peerPage;
    record.peerPage = nil;
    [(id)page setDelegate:nil];
    // A Chrome engine page's view is a container that outlives its contents. Left in the host, the
    // shown page's container stays unhidden above every page added later, which sit below it, and takes
    // their clicks.
    [page.view removeFromSuperview];
    [page close];
  }
}

/// The tab's pending navigation goes to the other engine: the old page closes and
/// the new one loads the address once ready.
- (void)switchTabWithID:(NSString *)tabID toEngine:(BrowserPageEngine)engine {
  auto it = _tabRecords.find(ToStdString(tabID));
  if (it == _tabRecords.end() || it->second.isClosing ||
      (engine == BrowserPageEngineChromium && BrowserUsesWebKitEngine())) {
    return;
  }
  TabRecord &record = it->second;
  NSString *leaving = record.peerPage.urlString ?: @"";
  record.engineBackURL = ([leaving hasPrefix:@"https://"] || [leaving hasPrefix:@"http://"]) ? ToStdString(leaving)
                                                                                           : std::string();
  // Chromium and WebKit keep separate cookies: the site's sign-in comes along
  // from the profile the Chromium page used. A private window's profile and
  // WebKit store are both ephemeral, so nothing reaches disk.
  NSArray<NSString *> *cookieDomains = nil;
  NSString *chromeCookieProfile = nil;
  if (id<BrowserChromePage> page = engine == BrowserPageEngineWebKit ? ChromePageOfRecord(record) : nil;
      page != nil && !BrowserUsesLadybirdEngine()) {
    NSMutableArray<NSString *> *history = [NSMutableArray array];
    for (NSDictionary<NSString *, NSString *> *entry in page.navigationEntries) {
      if (entry[@"url"].length > 0) {
        [history addObject:entry[@"url"]];
      }
    }
    cookieDomains = [BrowserEngineCookieTransfer domainsForPageURLString:ToNSString(record.latestURL)
                                                       historyURLStrings:history];
    chromeCookieProfile = record.profileCachePath ?: _profileCachePath;
  }
  [self retirePageForTabID:tabID record:record];
  // A replacement page may keep the address, but the connection belonged to the retired page.
  [self.delegate browserTabController:self didUpdateSecurityLevelForTabWithID:tabID urlString:leaving level:-1];
  it = _tabRecords.find(ToStdString(tabID));
  if (it == _tabRecords.end()) {
    return;
  }
  TabRecord &next = it->second;
  next.navigationPending = true;
  next.navigationDrainScheduled = false;
  next.initialNavigationEnabled = false;
  next.hasIssuedNavigation = false;
  next.openedByPage = false;
  if (engine == BrowserPageEngineWebKit) {
    [self startWebKitPageForTabID:tabID page:nil];
    if (cookieDomains.count > 0) {
      [self copyChromeCookiesOfProfilePath:chromeCookieProfile domains:cookieDomains toWebKitPageOfTabID:tabID];
    }
    return;
  }
  next.creationState = BrowserTabEngineCreationStateCreating;
  [self startChromePageForTabID:tabID page:nil];
}

/// Copies the cookies on the domains from the profile the Chrome page used into the tab's new WebKit page, which
/// loads once they are there, or after 3 seconds at most.
- (void)copyChromeCookiesOfProfilePath:(nullable NSString *)profilePath
                               domains:(NSArray<NSString *> *)domains
                   toWebKitPageOfTabID:(NSString *)tabID {
  auto it = _tabRecords.find(ToStdString(tabID));
  Class<BrowserChromeEngine> engine = BrowserChromeEngineClass();
  if (it == _tabRecords.end() || !IsWebKitRecord(it->second) ||
      ![(Class)engine respondsToSelector:@selector(copyCookiesOfProfilePath:ephemeral:completion:)]) {
    return;
  }
  BrowserWebKitPage *page = (BrowserWebKitPage *)it->second.peerPage;
  it->second.webKitCookiesPending = true;
  __weak BrowserTabController *weakSelf = self;
  __block BOOL finished = NO;
  void (^finish)(void) = ^{
    if (finished) return;
    finished = YES;
    [weakSelf finishCopyingCookiesToWebKitPage:page tabID:tabID];
  };
  NSArray<NSString *> *wanted = [domains copy];
  [engine copyCookiesOfProfilePath:profilePath
                         ephemeral:_usesEphemeralRequestContext
                        completion:^(NSArray<NSDictionary<NSString *, id> *> *all) {
                          if (finished) {
                            return;
                          }
                          NSMutableArray<NSString *> *cookieDomains = [NSMutableArray arrayWithCapacity:all.count];
                          for (NSDictionary<NSString *, id> *cookie in all) {
                            [cookieDomains addObject:cookie[@"domain"] ?: @""];
                          }
                          NSArray<NSDictionary<NSString *, id> *> *matching = [all
                              objectsAtIndexes:[BrowserEngineCookieTransfer cookieDomains:cookieDomains
                                                                          matchingDomains:wanted]];
                          [page addChromiumCookies:matching completion:finish];
                        }];
  dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 3 * NSEC_PER_SEC), dispatch_get_main_queue(), finish);
}

- (void)finishCopyingCookiesToWebKitPage:(BrowserWebKitPage *)page tabID:(NSString *)tabID {
  auto it = _tabRecords.find(ToStdString(tabID));
  if (it == _tabRecords.end() || it->second.peerPage != (id<BrowserPeerPage>)page || !it->second.webKitCookiesPending) {
    return;
  }
  it->second.webKitCookiesPending = false;
  [self scheduleNavigationForTabID:tabID];
}

/// A Chromium page is about to leave for a site that opens in WebKit.
- (BOOL)shouldMoveNavigationToWebKitFromTabID:(NSString *)tabID toURLString:(NSString *)urlString {
  auto it = _tabRecords.find(ToStdString(tabID));
  return it != _tabRecords.end() && !it->second.isClosing &&
         ChromePageOfRecord(it->second) != nil && it->second.hasIssuedNavigation &&
         [self engineForURLString:urlString] == BrowserPageEngineWebKit;
}

- (void)moveTabWithID:(NSString *)tabID toWebKitWithURLString:(NSString *)urlString {
  auto it = _tabRecords.find(ToStdString(tabID));
  if (it == _tabRecords.end() || it->second.isClosing || IsWebKitRecord(it->second)) {
    return;
  }
  it->second.latestURL = ToStdString(urlString);
  [self switchTabWithID:tabID toEngine:BrowserPageEngineWebKit];
}

/// Opens the shown page in the other engine and keeps that choice for its site.
- (void)openActiveTabInEngine:(NSInteger)rawEngine {
  const BrowserPageEngine engine = rawEngine == BrowserPageEngineWebKit ? BrowserPageEngineWebKit
                                                                       : BrowserPageEngineChromium;
  auto it = _tabRecords.find(ToStdString(_activeTabID));
  if (it == _tabRecords.end() || it->second.isClosing || [self record:it->second showsEngine:engine]) {
    return;
  }
  NSString *urlString =
      it->second.peerPage != nil ? it->second.peerPage.urlString : ToNSString(it->second.latestURL);
  if (!([urlString hasPrefix:@"https://"] || [urlString hasPrefix:@"http://"])) {
    return;
  }
  [BrowserPageEnginePolicy setEngine:engine forURLString:urlString];
  it->second.latestURL = ToStdString(urlString);
  [self switchTabWithID:_activeTabID toEngine:engine];
}

- (NSInteger)activeTabEngine {
  auto it = _tabRecords.find(ToStdString(_activeTabID));
  return it == _tabRecords.end() ? BrowserPageEngineChromium : [self engineOfRecord:it->second];
}

- (BOOL)activeTabCanSwitchEngine {
  auto it = _tabRecords.find(ToStdString(_activeTabID));
  // Without Chromium there is no other engine to move to.
  if (it == _tabRecords.end() || it->second.isClosing || !self.webKitPagesEnabled || _autoResizesPages ||
      BrowserUsesWebKitEngine()) {
    return NO;
  }
  NSString *urlString = it->second.peerPage.urlString ?: @"";
  return [urlString hasPrefix:@"https://"] || [urlString hasPrefix:@"http://"];
}

- (void)reportNavigationStateForTabID:(NSString *)tabID {
  auto it = _tabRecords.find(ToStdString(tabID));
  if (it == _tabRecords.end()) {
    return;
  }
  if (it->second.peerPage != nil) {
    [self handleNavigationStateChangeForTabID:tabID
                                    canGoBack:PeerPageCanGoBack(it->second.peerPage)
                                 canGoForward:it->second.peerPage.canGoForward];
  }
}

/// A tab with no earlier page in its engine goes back to the page it showed in the other one.
- (BOOL)goBackAcrossEnginesForRecord:(TabRecord &)record tabID:(NSString *)tabID {
  if (record.engineBackURL.empty()) {
    return NO;
  }
  record.latestURL = record.engineBackURL;
  record.engineBackURL.clear();
  record.navigationPending = true;
  [self scheduleNavigationForTabID:tabID];
  return YES;
}

#pragma mark - FairPlay bridge

/// A request from the FairPlay bridge script in a tab's Chromium page. The script
/// first asks whether the bridge is on for the page; the setting decides.
- (void)handleFairPlayMessage:(NSString *)json forTabID:(NSString *)tabID {
  auto it = _tabRecords.find(ToStdString(tabID));
  if (it == _tabRecords.end() || it->second.isClosing ||
      ChromePageOfRecord(it->second) == nil) {
    return;
  }
  TabRecord &record = it->second;
  NSDictionary *message = [NSJSONSerialization JSONObjectWithData:[json dataUsingEncoding:NSUTF8StringEncoding]
                                                          options:0
                                                            error:nil];
  if (![message isKindOfClass:NSDictionary.class]) {
    return;
  }
  NSString *operation = message[@"op"];
  NSString *urlString = ChromePageOfRecord(record).urlString;
  const BOOL on = [BrowserPageEnginePolicy bridgesFairPlayForURLString:urlString];
  if ([operation isEqualToString:@"hello"]) {
    [self sendFairPlayEvent:on ? @"{\"event\":\"config\",\"on\":true}" : @"{\"event\":\"config\",\"on\":false}"
                   toTabKey:it->first];
    return;
  }
  if (!on) {
    [record.fairPlayBridge stop];
    record.fairPlayBridge = nil;
    return;
  }
  if (record.fairPlayBridge == nil) {
    if ([operation isEqualToString:@"stop"]) {
      return;
    }
    __weak BrowserTabController *weakSelf = self;
    const std::string tabKey = it->first;
    record.fairPlayBridge = [[BrowserFairPlayAudioBridge alloc] initWithSend:^(NSString *event) {
      [weakSelf sendFairPlayEvent:event toTabKey:tabKey];
    }];
    record.fairPlayBridge.tabMuted = record.audioMuted;
  }
  [record.fairPlayBridge receive:json];
}

- (void)sendFairPlayEvent:(NSString *)json toTabKey:(const std::string &)tabKey {
  auto it = _tabRecords.find(tabKey);
  if (it == _tabRecords.end()) {
    return;
  }
  id<BrowserChromePage> chromePage = ChromePageOfRecord(it->second);
  if ([chromePage respondsToSelector:@selector(deliverBridgeMessage:channel:frameID:urlPrefix:)]) {
    [chromePage deliverBridgeMessage:json channel:@"fairPlay" frameID:nil urlPrefix:nil];
  }
}

- (void)stopFairPlayForRecord:(TabRecord &)record {
  [record.fairPlayBridge stop];
  record.fairPlayBridge = nil;
  [record.protectedVideo reset];
  record.protectedVideo = nil;
}

/// A request from the protected video bridge script in a tab's Chromium page.
/// The renderer installs the script only while the bridge is on.
- (void)handleProtectedVideoMessage:(NSString *)json data:(NSData *)data forTabID:(NSString *)tabID {
  auto it = _tabRecords.find(ToStdString(tabID));
  if (it == _tabRecords.end() || it->second.isClosing ||
      ChromePageOfRecord(it->second) == nil) {
    return;
  }
  TabRecord &record = it->second;
  if (record.protectedVideo == nil) {
    if ([json containsString:@"\"op\":\"reset\""]) {
      return;
    }
    __weak BrowserTabController *weakSelf = self;
    const std::string tabKey = it->first;
    record.protectedVideo = [[BrowserProtectedVideoBridge alloc] initWithSend:^(NSString *event) {
      [weakSelf sendProtectedVideoEvent:event toTabKey:tabKey];
    }];
    record.protectedVideo.tabMuted = record.audioMuted;
    record.protectedVideo.pageView = PageViewForRecord(record);
  }
  [record.protectedVideo receive:json data:data];
}

- (void)sendProtectedVideoEvent:(NSString *)json toTabKey:(const std::string &)tabKey {
  auto it = _tabRecords.find(tabKey);
  if (it == _tabRecords.end()) {
    return;
  }
  id<BrowserChromePage> chromePage = ChromePageOfRecord(it->second);
  if ([chromePage respondsToSelector:@selector(deliverBridgeMessage:channel:frameID:urlPrefix:)]) {
    [chromePage deliverBridgeMessage:json channel:@"protectedVideo" frameID:nil urlPrefix:nil];
  }
}

/// Videos the bridge draws follow their pages' place and visibility.
- (void)layoutProtectedVideos {
  for (auto &entry : _tabRecords) {
    if (entry.second.protectedVideo != nil) {
      entry.second.protectedVideo.pageView = PageViewForRecord(entry.second);
    }
  }
}

#pragma mark - Protected video prompt

/// Sites whose prompt was answered with Stay on Page this run, or in a
/// private window, where nothing is saved.
NSMutableSet<NSString *> *ProtectedVideoSitesNotAskedAgain() {
  static NSMutableSet<NSString *> *sites = [NSMutableSet set];
  return sites;
}

- (void)handleProtectedMediaFailureForTabID:(NSString *)tabID
                                  keySystem:(NSString *)keySystem
                                     reason:(NSString *)reason {
  auto it = _tabRecords.find(ToStdString(tabID));
  id<BrowserChromePage> chromePage =
      it != _tabRecords.end() && !BrowserUsesLadybirdEngine() ? ChromePageOfRecord(it->second) : nil;
  if (it == _tabRecords.end() || it->second.isClosing || chromePage == nil ||
      !self.webKitPagesEnabled || _autoResizesPages) {
    return;
  }
  NSString *urlString = chromePage.urlString;
  NSString *site = [BrowserPageEnginePolicy siteForURLString:urlString];
  const BrowserProtectedMediaAction action =
      [BrowserPageEnginePolicy protectedMediaActionForURLString:urlString
                                                      keySystem:keySystem
                                                         reason:reason
                                                  notAskedAgain:ProtectedVideoSitesNotAskedAgain()];
  if (site == nil || action == BrowserProtectedMediaActionIgnore) {
    return;
  }
  if (action == BrowserProtectedMediaActionMoveToWebKit) {
    it->second.latestURL = ToStdString(urlString);
    [self switchTabWithID:tabID toEngine:BrowserPageEngineWebKit];
    // Private windows remember nothing; elsewhere the site opens in WebKit from
    // now on, and its other open pages move too.
    if (!_usesEphemeralRequestContext) {
      [BrowserPageEnginePolicy rememberProtectedVideoSiteForURLString:urlString];
    }
    return;
  }
  [self dismissProtectedVideoPrompt];
  NSString *host = [NSURL URLWithString:urlString].host ?: site;
  BrowserProtectedVideoPromptView *prompt = [[BrowserProtectedVideoPromptView alloc] initWithHost:host];
  __weak BrowserTabController *weakSelf = self;
  prompt.onOpenInWebKit = ^{
    BrowserTabController *controller = weakSelf;
    [controller dismissProtectedVideoPrompt];
    auto found = controller->_tabRecords.find(ToStdString(tabID));
    if (found == controller->_tabRecords.end() || found->second.isClosing) return;
    if (!controller->_usesEphemeralRequestContext) {
      [BrowserPageEnginePolicy setEngine:BrowserPageEngineWebKit forURLString:urlString];
    }
    found->second.latestURL = ToStdString(urlString);
    [controller switchTabWithID:tabID toEngine:BrowserPageEngineWebKit];
  };
  prompt.onStay = ^{
    [ProtectedVideoSitesNotAskedAgain() addObject:site];
    [weakSelf dismissProtectedVideoPrompt];
  };
  prompt.onNeverAsk = ^{
    BrowserTabController *controller = weakSelf;
    if (controller != nil && !controller->_usesEphemeralRequestContext) {
      [BrowserPageEnginePolicy setEngine:BrowserPageEngineChromium forURLString:urlString];
    }
    [ProtectedVideoSitesNotAskedAgain() addObject:site];
    [controller dismissProtectedVideoPrompt];
  };
  _protectedVideoPrompt = prompt;
  _protectedVideoPromptTabID = [tabID copy];
  _protectedVideoPromptSite = [site copy];
  [_hostView addSubview:prompt positioned:NSWindowAbove relativeTo:nil];
  [self layoutProtectedVideoPrompt];
}

- (void)dismissProtectedVideoPrompt {
  [_protectedVideoPrompt removeFromSuperview];
  _protectedVideoPrompt = nil;
  _protectedVideoPromptTabID = nil;
  _protectedVideoPromptSite = nil;
}

/// Over the prompting tab's pane, hidden while that tab is off screen.
- (void)layoutProtectedVideoPrompt {
  if (_protectedVideoPrompt == nil) {
    return;
  }
  auto it = _tabRecords.find(ToStdString(_protectedVideoPromptTabID));
  if (it == _tabRecords.end() || !RecordHasPage(it->second)) {
    [self dismissProtectedVideoPrompt];
    return;
  }
  NSView *page = PageViewForRecord(it->second);
  const BOOL visible = [self isVisiblePaneTabID:_protectedVideoPromptTabID] && page != nil && !page.hidden;
  _protectedVideoPrompt.hidden = !visible;
  if (!visible) {
    return;
  }
  const NSRect pane = page.frame;
  const CGFloat width = MIN(BrowserProtectedVideoPromptView.width, MAX(NSWidth(pane) - 24, 0));
  const CGFloat height = BrowserProtectedVideoPromptView.height;
  const CGFloat y = _hostView.isFlipped ? NSMinY(pane) + 12 : NSMaxY(pane) - 12 - height;
  _protectedVideoPrompt.frame = NSMakeRect(NSMaxX(pane) - width - 12, y, width, height);
  [_hostView addSubview:_protectedVideoPrompt positioned:NSWindowAbove relativeTo:nil];
}

#pragma mark - BrowserWebKitPageDelegate

- (void)webKitPageDidChangeTitle:(BrowserWebKitPage *)page {
  NSString *tabID = [self tabIDForWebKitPage:page];
  if (tabID != nil) {
    [self handleTitleChange:page.title forTabID:tabID];
  }
}

- (void)webKitPageDidChangeURL:(BrowserWebKitPage *)page {
  NSString *tabID = [self tabIDForWebKitPage:page];
  if (tabID == nil) {
    return;
  }
  NSString *urlString = page.urlString;
  if (![(id)page isKindOfClass:BrowserWebKitPage.class]) {
    urlString = [BrowserChromeEngineInternalURLs displayURLStringFor:urlString];
  }
  [self handleAddressChange:urlString forTabID:tabID];
  [self reportSecurityLevelOfPage:(id<BrowserPeerPage>)page forTabID:tabID];
}

- (void)webKitPageDidChangeSecurityState:(id)page {
  NSString *tabID = [self tabIDForWebKitPage:page];
  if (tabID != nil) {
    [self reportSecurityLevelOfPage:(id<BrowserPeerPage>)page forTabID:tabID];
  }
}

/// The page's security level as its engine sees it, -1 where the engine can't say (Ladybird, an older Chrome engine):
/// no lock until the engine confirms a secure connection.
- (void)reportSecurityLevelOfPage:(id<BrowserPeerPage>)page forTabID:(NSString *)tabID {
  NSInteger level = [(id)page respondsToSelector:@selector(securityLevel)] ? page.securityLevel : -1;
  [self.delegate browserTabController:self
      didUpdateSecurityLevelForTabWithID:tabID
                               urlString:page.urlString ?: @""
                                   level:level];
}

- (void)webKitPageDidChangeLoading:(BrowserWebKitPage *)page {
  NSString *tabID = [self tabIDForWebKitPage:page];
  if (tabID != nil) {
    [self handleLoadingStateChangeForTabID:tabID isLoading:page.isLoading];
    [self reportSecurityLevelOfPage:(id<BrowserPeerPage>)page forTabID:tabID];
    // Whether Back skips the first blank page changes with each commit, which the engine's own back state misses.
    [self reportNavigationStateForTabID:tabID];
    if (!page.isLoading) {
      [self runLoadedUserScriptsInPage:(id<BrowserPeerPage>)page];
    }
  }
}

/// Ladybird has no way to run a script as a document starts: its page runs the site's Boost and the userscripts
/// once it has loaded, each at most once per document. A site sent to WebKit runs them as WebKit's own user scripts.
- (void)runLoadedUserScriptsInPage:(id<BrowserPeerPage>)page {
  if (!BrowserUsesLadybirdEngine() || [(id)page isKindOfClass:BrowserWebKitPage.class] ||
      _usesEphemeralRequestContext) {
    return;
  }
  NSMutableArray<NSString *> *scripts = [NSMutableArray arrayWithObject:BrowserProtocolHandlers.pageScript];
  if (BrowserPageScripts.boostScriptsProvider != nil) {
    [scripts addObjectsFromArray:BrowserPageScripts.boostScriptsProvider(page.urlString ?: @"")];
  }
  if (BrowserPageScripts.userScriptsProvider != nil) {
    [scripts addObjectsFromArray:BrowserPageScripts.userScriptsProvider(YES, YES)];
  }
  for (NSString *script in scripts) {
    // As an expression each runs as soon as the page takes it; Ladybird's page first tries a statement as one.
    [page evaluate:[NSString stringWithFormat:@"(() => {\n%@\n})()", script]
        completion:^(NSString *_Nullable) {
        }];
  }
}

- (void)webKitPageDidChangeNavigationState:(BrowserWebKitPage *)page {
  NSString *tabID = [self tabIDForWebKitPage:page];
  if (tabID != nil) {
    [self reportNavigationStateForTabID:tabID];
  }
}

- (void)webKitPage:(BrowserWebKitPage *)page didChangeFaviconURLString:(NSString *)urlString {
  NSString *tabID = [self tabIDForWebKitPage:page];
  if (tabID != nil && urlString.length > 0) {
    [self handleFaviconURLChange:urlString forTabID:tabID];
  }
}

- (nullable BrowserWebKitPage *)webKitPage:(BrowserWebKitPage *)page
                         createPageWith:(WKWebViewConfiguration *)configuration
                              urlString:(NSString *)urlString
                           inBackground:(BOOL)inBackground {
  NSString *openerID = [self tabIDForWebKitPage:page];
  if (openerID == nil) {
    return nil;
  }
  auto opener = _tabRecords.find(ToStdString(openerID));
  NSString *tabID = NSUUID.UUID.UUIDString;
  TabRecord record;
  record.profileCachePath = opener->second.profileCachePath;
  record.latestURL = ToStdString(urlString.length > 0 ? urlString : @"about:blank");
  // WebKit loads the opened page itself.
  record.navigationPending = false;
  record.hasIssuedNavigation = true;
  record.openedByPage = true;
  _tabRecords[ToStdString(tabID)] = record;
  const BOOL isActive = (!inBackground && ![_agentTabIDs containsObject:openerID]) || _activeTabID == nil;
  if (isActive) {
    _activeTabID = [tabID copy];
  }
  [self.delegate browserTabController:self
                      didCreateTabWithID:tabID
                                   title:DefaultTitleForURLString(urlString)
                               urlString:urlString.length > 0 ? urlString : @"about:blank"
                                isActive:isActive];
  id<BrowserTabControllerDelegate> delegate = self.delegate;
  if ([delegate respondsToSelector:@selector(browserTabController:didOpenTabWithID:fromTabWithID:)]) {
    [delegate browserTabController:self didOpenTabWithID:tabID fromTabWithID:openerID];
  }
  BrowserWebKitPage *opened = [[BrowserWebKitPage alloc] initWithConfiguration:configuration];
  [self startWebKitPageForTabID:tabID page:opened];
  return opened;
}

// A pinned tab's WebKit page asks as the Chrome engine's does (`chromePage:peeksLinkToURLString:`), where a card can
// open.
- (BOOL)webKitPage:(BrowserWebKitPage *)page peeksLinkToURLString:(NSString *)urlString {
  NSString *tabID = [self tabIDForWebKitPage:page];
  if (tabID == nil || !BrowserPeekShowsEngine() || ![self shouldPeekNavigationFromTabID:tabID toURLString:urlString]) {
    return NO;
  }
  // After WebKit has cancelled this navigation.
  __weak BrowserTabController *weakSelf = self;
  dispatch_async(dispatch_get_main_queue(), ^{
    [weakSelf showPeekWithURLString:urlString];
  });
  return YES;
}

- (void)webKitPage:(BrowserWebKitPage *)page openURLStringInNewTab:(NSString *)urlString inBackground:(BOOL)inBackground {
  NSString *tabID = [self tabIDForWebKitPage:page];
  if (tabID == nil) return;
  auto record = _tabRecords.find(ToStdString(tabID));
  if (record != _tabRecords.end() && !record->second.isClosing) {
    [self openTabWithURLString:urlString fromTabID:tabID makeActive:!inBackground];
  }
}

- (void)webKitPageDidRequestClose:(BrowserWebKitPage *)page {
  NSString *tabID = [self tabIDForWebKitPage:page];
  auto it = _tabRecords.find(ToStdString(tabID));
  if (tabID == nil || it == _tabRecords.end()) {
    return;
  }
  // A Chrome engine page is gone by now (Chrome closed it for its script or an extension, or once its
  // unload handlers ran as its tab closed), so its tab goes.
  if (!it->second.closeRequestID.empty()) {
    [self closeRequestedTabWithID:tabID requestID:ToNSString(it->second.closeRequestID)];
    return;
  }
  if (it->second.openedByPage || ChromePageOfRecord(it->second) != nil) {
    [self closeTabWithID:tabID forceClose:YES];
  }
}

- (void)chromePageDidCancelClose:(id)page {
  NSString *tabID = [self tabIDForWebKitPage:page];
  auto it = _tabRecords.find(ToStdString(tabID));
  if (tabID == nil || it == _tabRecords.end()) {
    return;
  }
  it->second.isClosing = false;
  if (it->second.closeRequestID.empty()) {
    return;
  }
  NSString *requestID = ToNSString(it->second.closeRequestID);
  it->second.closeRequestID.clear();
  [self notifyCloseRequestForTabID:tabID requestID:requestID outcome:BrowserTabCloseRequestOutcomeCancelled];
}

// The window's other Chrome engine tabs, in the sidebar's order, as the screen share picker offers them.
- (NSArray<BrowserScreenShareTab *> *)screenShareTabsExcludingTabID:(NSString *)excludedTabID {
  id<BrowserTabControllerDelegate> delegate = self.delegate;
  NSArray<NSString *> *order = [delegate respondsToSelector:@selector(browserTabControllerTabIDsInOrder:)]
                                   ? [delegate browserTabControllerTabIDsInOrder:self]
                                   : @[];
  NSMutableArray<NSString *> *tabIDs = [order mutableCopy];
  for (const auto &entry : _tabRecords) {
    NSString *tabID = ToNSString(entry.first);
    if (![tabIDs containsObject:tabID]) {
      [tabIDs addObject:tabID];
    }
  }
  auto owner = _tabRecords.find(ToStdString(excludedTabID));
  if (owner == _tabRecords.end()) {
    return @[];
  }
  NSString *ownerPath = owner->second.profileCachePath ?: _profileCachePath ?: @"";
  NSMutableArray<BrowserScreenShareTab *> *tabs = [NSMutableArray array];
  for (NSString *tabID in tabIDs) {
    auto it = _tabRecords.find(ToStdString(tabID));
    if ([tabID isEqualToString:excludedTabID] || it == _tabRecords.end() || it->second.isClosing) {
      continue;
    }
    id page = it->second.peerPage;
    NSString *profilePath = it->second.profileCachePath ?: _profileCachePath ?: @"";
    if (![profilePath isEqualToString:ownerPath] || ![page respondsToSelector:@selector(tabCaptureID)]) {
      continue;
    }
    NSString *mediaID = [(id<BrowserChromePage>)page tabCaptureID];
    NSString *urlString = [(id<BrowserPeerPage>)page urlString] ?: @"";
    if (mediaID.length == 0 || ![BrowserScreenShareTab canShareURLString:urlString]) {
      continue;
    }
    NSString *favicon = it->second.faviconURL.empty() ? nil : ToNSString(it->second.faviconURL);
    [tabs addObject:[[BrowserScreenShareTab alloc] initWithMediaID:mediaID
                                                             title:[(id<BrowserPeerPage>)page title] ?: @""
                                                         urlString:urlString
                                                  faviconURLString:favicon]];
  }
  return tabs;
}

- (void)chromePage:(id)page didShareTab:(nullable id)sharedPage {
  NSString *tabID = [self tabIDForWebKitPage:page];
  id<BrowserTabControllerDelegate> delegate = self.delegate;
  if (tabID == nil ||
      ![delegate respondsToSelector:@selector(browserTabController:didChangeTabShareForTabWithID:sharedTabID:)]) {
    return;
  }
  NSString *sharedTabID = sharedPage ? ([self tabIDForWebKitPage:sharedPage] ?: @"") : nil;
  [delegate browserTabController:self didChangeTabShareForTabWithID:tabID sharedTabID:sharedTabID];
}

- (BOOL)shareTabWithID:(NSString *)tabID insteadForTabWithID:(NSString *)capturerTabID {
  auto capturer = _tabRecords.find(ToStdString(capturerTabID));
  auto shared = _tabRecords.find(ToStdString(tabID));
  if (capturer == _tabRecords.end() || capturer->second.isClosing || ![self canShareTabWithID:tabID unloadedURLString:nil]) {
    return NO;
  }
  id page = capturer->second.peerPage;
  id target = shared->second.peerPage;
  if (target == nil || ![page respondsToSelector:@selector(shareTabInstead:)]) {
    return NO;
  }
  return [(id<BrowserChromePage>)page shareTabInstead:target];
}

- (BOOL)canShareTabWithID:(NSString *)tabID unloadedURLString:(nullable NSString *)urlString {
  if (urlString != nil) {
    return [self engineForURLString:urlString] == BrowserPageEngineChromium;
  }
  auto it = _tabRecords.find(ToStdString(tabID));
  return it != _tabRecords.end() && !it->second.isClosing &&
         [it->second.peerPage respondsToSelector:@selector(tabCaptureID)];
}

- (void)chromePage:(id)page
    requestScreenShareForOrigin:(NSString *)origin
                     completion:(void (^)(NSString *_Nullable mediaID))completion {
  NSString *tabID = [self tabIDForWebKitPage:page];
  void (^done)(NSString *) = [completion copy];
  if (tabID == nil || _tabRecords.find(ToStdString(tabID)) == _tabRecords.end()) {
    done(nil);
    return;
  }
  if (_screenSharePickers == nil) {
    _screenSharePickers = [NSMutableDictionary dictionary];
  }
  if (_screenSharePickers[tabID] != nil) {
    done(nil);
    return;
  }
  __weak BrowserTabController *weakSelf = self;
  BrowserScreenSharePicker *picker = [[BrowserScreenSharePicker alloc]
      initWithWindow:[self dialogWindowForTabID:tabID]
              origin:origin
                tabs:[self screenShareTabsExcludingTabID:tabID]
          completion:^(NSString *mediaID) {
            BrowserTabController *owner = weakSelf;
            if (owner) {
              [owner->_screenSharePickers removeObjectForKey:tabID];
            }
            done(mediaID);
          }];
  _screenSharePickers[tabID] = picker;
  [picker present];
}

- (BOOL)chromePage:(id)page handsOverURLString:(NSString *)urlString mainFrame:(BOOL)mainFrame {
  NSString *tabID = [self tabIDForWebKitPage:page];
  if (tabID == nil) {
    return NO;
  }
  BOOL signInCallback = NO;
  __weak BrowserTabController *owner = self;
  BOOL (^isLive)(void) = ^BOOL {
    BrowserTabController *controller = owner;
    if (!controller) return NO;
    auto record = controller->_tabRecords.find(ToStdString(tabID));
    return record != controller->_tabRecords.end() && !record->second.isClosing && record->second.peerPage == page;
  };
  void (^privatePage)(NSURL *) = nil;
  if (_usesEphemeralRequestContext) {
    privatePage = ^(NSURL *target) {
      [owner openTabWithURLString:target.absoluteString fromTabID:tabID makeActive:YES];
    };
  }
  if (!HandOverChromeEngineURL(urlString, mainFrame, [self tabWindow], &signInCallback, isLive, privatePage)) {
    return NO;
  }
  // A sign-in's tab closes at its callback, as its small window does.
  if (signInCallback && [_signInTabID isEqualToString:tabID]) {
    _signInTabID = nil;
    __weak BrowserTabController *weakSelf = self;
    dispatch_async(dispatch_get_main_queue(), ^{
      [weakSelf closeTabWithID:tabID];
    });
  }
  return YES;
}

/// The sign-in's tab closed before its callback: the sign-in ends, as when its small window closes.
- (void)endSignInTabWithID:(NSString *)tabID cancelled:(BOOL)cancelled {
  if (tabID == nil || ![_signInTabID isEqualToString:tabID]) {
    return;
  }
  _signInTabID = nil;
  if (cancelled) {
    [NSNotificationCenter.defaultCenter postNotificationName:BrowserSignInEvents.windowDidClose object:nil];
  }
}

- (BOOL)chromePage:(id)page movesToWebKitURLString:(NSString *)urlString {
  NSString *tabID = [self tabIDForWebKitPage:page];
  if (tabID == nil || BrowserUsesLadybirdEngine() ||
      ![self shouldMoveNavigationToWebKitFromTabID:tabID toURLString:urlString]) {
    return NO;
  }
  // After Chrome has cancelled this navigation.
  __weak BrowserTabController *weakSelf = self;
  dispatch_async(dispatch_get_main_queue(), ^{
    [weakSelf moveTabWithID:tabID toWebKitWithURLString:urlString];
  });
  return YES;
}

// The tools a Chrome engine page shows dock beside it before they are on screen; docked, they show their own close
// button.
- (NSInteger)chromePageDevToolsDockSide:(id)page {
  return BrowserDevToolsDockMenu.currentSide;
}

- (void)chromePage:(id)page willShowDevToolsWindow:(NSWindow *)window {
  NSString *tabID = [self tabIDForWebKitPage:page];
  if (tabID == nil || window.parentWindow != nil ||
      BrowserDevToolsDockMenu.currentSide == BrowserDevToolsDockSideWindow) {
    return;
  }
  // A request waiting for these tools has them now.
  if ([_pendingDevToolsTabID isEqualToString:tabID]) {
    _pendingDevToolsTabID = nil;
    _windowsBeforeDevTools = nil;
  }
  [self dockDevToolsWindow:window forTabID:tabID];
}

- (BOOL)chromePage:(id)page peeksLinkToURLString:(NSString *)urlString {
  NSString *tabID = [self tabIDForWebKitPage:page];
  if (tabID == nil || ![self shouldPeekNavigationFromTabID:tabID toURLString:urlString]) {
    return NO;
  }
  // After Chrome has cancelled this navigation.
  __weak BrowserTabController *weakSelf = self;
  dispatch_async(dispatch_get_main_queue(), ^{
    [weakSelf showPeekWithURLString:urlString];
  });
  return YES;
}

// Shift-click opens Peek and Option-Command-click a small window.
- (BOOL)chromePage:(id)page
     openURLString:(NSString *)urlString
       disposition:(NSInteger)disposition
       userGesture:(BOOL)userGesture {
  NSString *openerID = [self tabIDForWebKitPage:page];
  if (openerID == nil) {
    return NO;
  }
  // Let Chrome create the real page, including its referrer, POST body and opener policy.
  if ([_agentTabIDs containsObject:openerID]) {
    return NO;
  }
  if (disposition == kDispositionNewWindow && userGesture && BrowserPeekSettings.isEnabled) {
    [self showPeekWithURLString:urlString];
    return YES;
  }
  if (IsOptionCommandClick(disposition, userGesture)) {
    [self showLittleWindowWithURLString:urlString];
    return YES;
  }
  return NO;
}

- (NSArray<NSString *> *)chromePage:(id)page
    scriptsForDocumentInFrameWithURLString:(NSString *)frameURLString
                         documentURLString:(NSString *)documentURLString
                                 mainFrame:(BOOL)mainFrame {
  if ([self tabIDForWebKitPage:page] == nil) {
    return @[];
  }
  return DocumentStartScripts(self, self.pageLoadStartScript, frameURLString, documentURLString, mainFrame);
}

- (NSArray<NSDictionary<NSString *, id> *> *)chromePage:(id)page
                            contextMenuItemsForContext:(NSDictionary<NSString *, id> *)context
                                           chromeItems:(NSArray<NSDictionary<NSString *, id> *> *)chromeItems {
  if ([self tabIDForWebKitPage:page] == nil) {
    return nil;
  }
  _contextMenuContext = [context copy];
  NSString *searchEngineName = self.searchEngineNameProvider ? self.searchEngineNameProvider() : nil;
  return BrowserPageMenuForHistory(page, PageContextMenuItems(context, chromeItems, YES, searchEngineName));
}

// OpenArc's own items of a page's context menu (`PageContextMenuItems`); the window runs what needs it.
- (void)chromePage:(id)page performContextMenuCommand:(NSString *)command {
  NSString *tabID = [self tabIDForWebKitPage:page];
  NSDictionary<NSString *, id> *context = _contextMenuContext;
  if (tabID == nil || context == nil) {
    return;
  }
  NSString *(^value)(NSString *) = ^NSString *(NSString *key) {
    return [context[key] isKindOfClass:NSString.class] ? context[key] : @"";
  };
  NSString *link = value(@"link");
  NSString *source = value(@"source");
  if ([command isEqualToString:@"openLinkInLittleWindow"]) {
    if (link.length > 0) {
      [self showLittleWindowWithURLString:link];
    }
    return;
  }
  if ([command isEqualToString:@"languageSettings"]) {
    [self createTabWithURLString:@"openarc://settings/languages" makeActive:YES];
    return;
  }
  if ([command isEqualToString:@"searchImage"]) {
    NSURLComponents *lens = [NSURLComponents componentsWithString:@"https://lens.google.com/uploadbyurl"];
    lens.queryItems = @[ [NSURLQueryItem queryItemWithName:@"url" value:source] ];
    if (lens.URL != nil) {
      [self createTabWithURLString:lens.URL.absoluteString makeActive:YES];
    }
    return;
  }
  id<BrowserTabControllerDelegate> delegate = self.delegate;
  if (![delegate respondsToSelector:@selector(browserTabController:performPageContextCommand:argument:)]) {
    return;
  }
  if ([command isEqualToString:@"captureImage"]) {
    if (source.length == 0 || ![page respondsToSelector:@selector(downloadImageAtURLString:completion:)]) {
      return;
    }
    __weak BrowserTabController *weakSelf = self;
    [(id<BrowserChromePage>)page downloadImageAtURLString:source
                                               completion:^(NSData *png) {
                                                 BrowserTabController *strongSelf = weakSelf;
                                                 if (strongSelf == nil || png.length == 0) {
                                                   return;
                                                 }
                                                 [strongSelf.delegate
                                                     browserTabController:strongSelf
                                                performPageContextCommand:@"captureImage"
                                                                 argument:[png base64EncodedStringWithOptions:0]];
                                               }];
    return;
  }
  // The window's commands for a link take its address, Search the selection.
  static NSDictionary<NSString *, NSString *> *const linkCommands = @{
    @"openLinkInNewWindow" : @"openInNewWindow",
    @"openLinkInSplitView" : @"openInSplitView",
    @"openLinkInIncognito" : @"openInIncognito",
  };
  if (NSString *windowCommand = linkCommands[command]) {
    if (link.length > 0) {
      [delegate browserTabController:self performPageContextCommand:windowCommand argument:link];
    }
    return;
  }
  if ([command isEqualToString:@"searchForSelection"]) {
    [delegate browserTabController:self performPageContextCommand:command argument:value(@"selection")];
    return;
  }
  static NSSet<NSString *> *const windowCommands = [NSSet setWithArray:@[
    @"copyLinkToHighlight", @"highlightSelection", @"savePage", @"viewSource", @"translatePage", @"importPasswords"
  ]];
  if ([windowCommands containsObject:command]) {
    [delegate browserTabController:self performPageContextCommand:command argument:@""];
  }
}

// What the app's scripts in a Chrome page's frame post over the page bridge.
- (void)chromePage:(id)page
    didReceiveBridgeMessage:(NSString *)json
                    channel:(NSString *)channel
                       data:(nullable NSData *)data
                    frameID:(NSString *)frameID
             frameURLString:(NSString *)frameURLString
                  mainFrame:(BOOL)mainFrame {
  NSString *tabID = [self tabIDForWebKitPage:page];
  if (tabID == nil) {
    return;
  }
  [self handleBridgeMessage:json
                    channel:channel
                       data:data
                    frameID:frameID
             frameURLString:frameURLString
                  mainFrame:mainFrame
                   forTabID:tabID];
}

- (void)handleBridgeMessage:(NSString *)json
                    channel:(NSString *)channel
                       data:(nullable NSData *)data
                    frameID:(NSString *)frameID
             frameURLString:(NSString *)frameURLString
                  mainFrame:(BOOL)mainFrame
                   forTabID:(NSString *)tabID {
  // The bridges and the native players they drive are the page's own; frames inside it have none.
  if ([channel isEqualToString:@"fairPlay"]) {
    if (mainFrame) {
      [self handleFairPlayMessage:json forTabID:tabID];
    }
    return;
  }
  if ([channel isEqualToString:@"protectedVideo"]) {
    if (mainFrame) {
      [self handleProtectedVideoMessage:json data:data forTabID:tabID];
    }
    return;
  }
  NSDictionary *message = [NSJSONSerialization JSONObjectWithData:[json dataUsingEncoding:NSUTF8StringEncoding]
                                                          options:0
                                                            error:nil];
  if (![message isKindOfClass:NSDictionary.class]) {
    return;
  }
  if ([channel isEqualToString:@"protectedMedia"]) {
    NSString *keySystem = message[@"keySystem"];
    NSString *reason = message[@"reason"];
    if (![keySystem isKindOfClass:NSString.class] || ![reason isKindOfClass:NSString.class]) {
      return;
    }
    // Moving to WebKit closes the page, which Chrome is still dispatching this message for.
    __weak BrowserTabController *weakSelf = self;
    dispatch_async(dispatch_get_main_queue(), ^{
      [weakSelf handleProtectedMediaFailureForTabID:tabID keySystem:keySystem reason:reason];
    });
    return;
  }
  if (![channel isEqualToString:@"forms"]) {
    return;
  }
  // Chrome's own password manager finds password forms and sign-ins on this engine (password-prompts.patch);
  // addresses and cards are OpenArc's.
  NSString *type = message[@"type"];
  id<BrowserTabControllerDelegate> delegate = self.delegate;
  if ([type isEqualToString:@"addressForm"] &&
      [delegate respondsToSelector:@selector(browserTabController:didFindAddressFormInTabWithID:frameID:urlString:)]) {
    [delegate browserTabController:self
        didFindAddressFormInTabWithID:tabID
                              frameID:frameID
                            urlString:frameURLString];
  } else if ([type isEqualToString:@"cardForm"] &&
             [delegate respondsToSelector:@selector(browserTabController:didFindCardFormInTabWithID:frameID:urlString:)]) {
    [delegate browserTabController:self didFindCardFormInTabWithID:tabID frameID:frameID urlString:frameURLString];
  } else if ([type isEqualToString:@"addressSubmit"] && [message[@"json"] isKindOfClass:NSString.class] &&
             [delegate respondsToSelector:@selector(browserTabController:didSubmitAddressInTabWithID:urlString:json:)]) {
    [delegate browserTabController:self
        didSubmitAddressInTabWithID:tabID
                          urlString:frameURLString
                               json:message[@"json"]];
  }
}

- (void)chromePage:(id)page didAutoResizeToSize:(NSSize)size {
  if (self.onPageContentSizeChange != nil) {
    self.onPageContentSizeChange(size);
  }
}

- (void)chromePageRequestsActivation:(id)page {
  NSString *tabID = [self tabIDForWebKitPage:page];
  if (tabID && [_agentTabIDs containsObject:tabID]) {
    return;
  }
  auto it = _tabRecords.find(ToStdString(tabID));
  if (tabID == nil || it == _tabRecords.end() || it->second.isClosing) {
    return;
  }
  id<BrowserTabControllerDelegate> delegate = self.delegate;
  if ([delegate respondsToSelector:@selector(browserTabController:didRequestActivationOfTabWithID:)]) {
    [delegate browserTabController:self didRequestActivationOfTabWithID:tabID];
  }
}

- (void)webKitPage:(BrowserWebKitPage *)page
    didChangeMediaAudible:(BOOL)audible
                  playing:(BOOL)playing
                   paused:(BOOL)paused
                    video:(BOOL)video
                    title:(NSString *)title {
  NSString *tabID = [self tabIDForWebKitPage:page];
  auto it = _tabRecords.find(ToStdString(tabID));
  if (tabID == nil || it == _tabRecords.end()) {
    return;
  }
  MediaFrameState state;
  state.audible = audible;
  state.playing = playing;
  state.paused = paused;
  state.video = video;
  state.title = ToStdString(title);
  state.pictureInPicture = it->second.peerPictureInPicture;
  [self reportMedia:state forTabID:tabID record:it->second];
}

- (void)webKitPage:(BrowserWebKitPage *)page didChangeFullscreen:(BOOL)fullscreen {
  // WebKit shows a page in fullscreen in a window of its own; a Chrome engine page fills this window.
  if ([page isKindOfClass:BrowserWebKitPage.class]) {
    return;
  }
  NSString *tabID = [self tabIDForWebKitPage:page];
  if (tabID != nil) {
    [self handlePageFullscreen:fullscreen forTabID:tabID];
  }
}

- (void)webKitPage:(BrowserWebKitPage *)page didChangeCaptureVideo:(BOOL)video audio:(BOOL)audio {
  NSString *tabID = [self tabIDForWebKitPage:page];
  id<BrowserTabControllerDelegate> delegate = self.delegate;
  if (tabID != nil &&
      [delegate respondsToSelector:@selector(browserTabController:didChangeCaptureForTabWithID:video:audio:)]) {
    [delegate browserTabController:self didChangeCaptureForTabWithID:tabID video:video audio:audio];
  }
}

- (void)webKitPage:(BrowserWebKitPage *)page didFindMatch:(BOOL)found {
  [self webKitPage:page didFindMatches:found ? 1 : 0 activeOrdinal:found ? 1 : 0];
}

- (void)webKitPage:(BrowserWebKitPage *)page didFindMatches:(NSInteger)count activeOrdinal:(NSInteger)activeOrdinal {
  NSString *tabID = [self tabIDForWebKitPage:page];
  if (tabID != nil) {
    [self handleFindResultForTabID:tabID matchCount:count activeMatchOrdinal:activeOrdinal finalUpdate:YES];
  }
}

- (void)webKitPageDidBecomeFocused:(BrowserWebKitPage *)page {
  [self handleFocusForTabID:[self tabIDForWebKitPage:page]];
}

#pragma mark - BrowserChromePageDelegate

- (void)chromePage:(id)page didOpenPage:(id<BrowserPeerPage>)opened inBackground:(BOOL)inBackground {
  if (AgentChromeTargets().count && BrowserUsesChromium() &&
      ![(id)opened isKindOfClass:NSClassFromString(@"OpenArcLadybirdPage")]) {
    __weak BrowserTabController *weakSelf = self;
    ReadTargetInfo((id<BrowserChromePage>)opened, ^(NSDictionary *info) {
      NSString *source = info[@"openerId"];
      if (source.length) {
        for (id<BrowserChromePage> candidate in AgentChromeTargets()) {
          if (![source isEqualToString:[AgentChromeTargets() objectForKey:candidate]]) {
            continue;
          }
          BrowserTabController *owner = (BrowserTabController *)candidate.delegate;
          if ([owner isKindOfClass:BrowserTabController.class] &&
              [owner->_agentTabIDs containsObject:[owner tabIDForWebKitPage:candidate]]) {
            [owner adoptPage:opened fromPage:candidate inBackground:YES];
            return;
          }
        }
      }
      BrowserTabController *controller = weakSelf;
      if (controller) {
        [controller adoptPage:opened fromPage:page inBackground:inBackground];
      } else {
        [opened close];
      }
    });
    return;
  }
  [self adoptPage:opened fromPage:page inBackground:inBackground];
}

- (void)adoptPage:(id<BrowserPeerPage>)opened fromPage:(id)page inBackground:(BOOL)inBackground {
  NSString *openerID = [self tabIDForWebKitPage:page];
  auto opener = _tabRecords.find(ToStdString(openerID));
  if (openerID == nil || opener == _tabRecords.end()) {
    [opened close];
    return;
  }
  [self adoptOpenedChromePage:opened
                  openerTabID:openerID
             profileCachePath:opener->second.profileCachePath
                 inBackground:inBackground];
}

/// A page another page opened becomes a tab of its own, which keeps its opener; a Peek card's has no opener tab.
- (void)adoptOpenedChromePage:(id<BrowserPeerPage>)opened
                  openerTabID:(nullable NSString *)openerID
             profileCachePath:(nullable NSString *)profileCachePath
                 inBackground:(BOOL)inBackground {
  NSString *urlString = opened.urlString.length > 0 ? opened.urlString : @"about:blank";
  NSString *tabID = NSUUID.UUID.UUIDString;
  TabRecord record;
  record.profileCachePath = profileCachePath;
  record.latestURL = ToStdString(urlString);
  // Chrome loads the opened page itself.
  record.navigationPending = false;
  record.hasIssuedNavigation = true;
  record.openedByPage = true;
  _tabRecords[ToStdString(tabID)] = record;
  const BOOL isActive = (!inBackground && ![_agentTabIDs containsObject:openerID]) || _activeTabID == nil;
  if (isActive) {
    _activeTabID = [tabID copy];
  }
  [self.delegate browserTabController:self
                      didCreateTabWithID:tabID
                                   title:DefaultTitleForURLString(urlString)
                               urlString:urlString
                                isActive:isActive];
  id<BrowserTabControllerDelegate> delegate = self.delegate;
  if (openerID != nil && [delegate respondsToSelector:@selector(browserTabController:didOpenTabWithID:fromTabWithID:)]) {
    [delegate browserTabController:self didOpenTabWithID:tabID fromTabWithID:openerID];
  }
  [self startChromePageForTabID:tabID page:(id<BrowserChromePage>)opened];
}

- (void)chromePage:(id)page
    didFindMatches:(NSInteger)matchCount
     activeOrdinal:(NSInteger)activeMatchOrdinal
       finalUpdate:(BOOL)finalUpdate {
  NSString *tabID = [self tabIDForWebKitPage:page];
  if (tabID != nil) {
    [self handleFindResultForTabID:tabID
                        matchCount:matchCount
                activeMatchOrdinal:activeMatchOrdinal
                       finalUpdate:finalUpdate];
  }
}

- (void)chromePage:(id)page didChangePictureInPicture:(BOOL)active {
  NSString *tabID = [self tabIDForWebKitPage:page];
  auto it = _tabRecords.find(ToStdString(tabID));
  if (tabID == nil || it == _tabRecords.end()) {
    return;
  }
  it->second.peerPictureInPicture = active;
  MediaFrameState state = it->second.reportedMedia;
  state.pictureInPicture = active;
  [self reportMedia:state forTabID:tabID record:it->second];
}

- (void)chromePage:(id)page didChangeStatus:(NSString *)status {
  NSString *tabID = [self tabIDForWebKitPage:page];
  id<BrowserTabControllerDelegate> delegate = self.delegate;
  if (tabID != nil && [delegate respondsToSelector:@selector(browserTabController:didChangeStatus:forTabWithID:)]) {
    [delegate browserTabController:self didChangeStatus:status forTabWithID:tabID];
  }
}

- (void)chromePage:(id)page didFindPasswordFormInFrame:(NSString *)frameID urlString:(NSString *)urlString {
  NSString *tabID = [self tabIDForWebKitPage:page];
  id<BrowserTabControllerDelegate> delegate = self.delegate;
  if (tabID != nil &&
      [delegate respondsToSelector:@selector(browserTabController:didFindPasswordFormInTabWithID:frameID:urlString:)]) {
    [delegate browserTabController:self didFindPasswordFormInTabWithID:tabID frameID:frameID urlString:urlString];
  }
}

- (void)chromePage:(id)page
    didSubmitPasswordWithURLString:(NSString *)urlString
                          username:(NSString *)username
                          password:(NSString *)password {
  NSString *tabID = [self tabIDForWebKitPage:page];
  id<BrowserTabControllerDelegate> delegate = self.delegate;
  if (tabID != nil &&
      [delegate respondsToSelector:@selector(browserTabController:didSubmitPasswordInTabWithID:urlString:username:password:)]) {
    [delegate browserTabController:self
        didSubmitPasswordInTabWithID:tabID
                           urlString:urlString
                            username:username
                            password:password];
  }
}

- (void)chromePage:(id)page renderProcessTerminatedWithErrorCode:(NSInteger)errorCode {
  NSString *tabID = [self tabIDForWebKitPage:page];
  if (tabID != nil) {
    [self handleRenderProcessTerminatedForTabID:tabID errorCode:static_cast<int>(errorCode)];
  }
}

// Escape takes a page out of fullscreen before the page sees it, as Chrome does; Command-Left and
// Command-Right go back and forward when the page leaves them alone.
- (BOOL)chromePage:(id)page handleKeyEvent:(NSEvent *)event unhandled:(BOOL)unhandled {
  constexpr unsigned short kEscapeKeyCode = 53;
  constexpr unsigned short kLeftArrowKeyCode = 123;
  constexpr unsigned short kRightArrowKeyCode = 124;
  id<BrowserPeerPage> peer = page;
  NSString *offeredTabID = [self tabIDForWebKitPage:page];
  id<BrowserTabControllerDelegate> delegate = self.delegate;
  if (offeredTabID != nil && event.type == NSEventTypeKeyDown && !event.isARepeat &&
      [delegate respondsToSelector:@selector(browserTabController:offeredKeyEvent:unhandled:forTabWithID:)]) {
    [delegate browserTabController:self offeredKeyEvent:event unhandled:unhandled forTabWithID:offeredTabID];
  }
  if (!unhandled) {
    if (event.keyCode == kEscapeKeyCode && peer.isFullscreen) {
      [peer exitFullscreen];
      return YES;
    }
    return NO;
  }
  const NSEventModifierFlags modifiers =
      event.modifierFlags & (NSEventModifierFlagCommand | NSEventModifierFlagShift | NSEventModifierFlagControl |
                             NSEventModifierFlagOption);
  if (modifiers != NSEventModifierFlagCommand) {
    return NO;
  }
  if (event.keyCode == kLeftArrowKeyCode && PeerPageCanGoBack(peer)) {
    [peer goBack];
    return YES;
  }
  if (event.keyCode == kRightArrowKeyCode && peer.canGoForward) {
    [peer goForward];
    return YES;
  }
  return NO;
}

/// Chrome's permission prompts go to the page's prompt; Chrome remembers the answer.
- (BOOL)chromePage:(id)page
    requestSitePermissionPrompt:(uint64_t)promptID
                         origin:(NSString *)origin
                          kinds:(NSArray<NSString *> *)kinds
                       decision:(void (^)(NSNumber *_Nullable))decision {
  NSString *tabID = [self tabIDForWebKitPage:page];
  if (tabID == nil || kinds.count == 0) {
    return NO;
  }
  PendingSitePermission pending;
  pending.chromeDecision = decision;
  pending.promptID = promptID;
  [self requestSitePermissionForTabID:tabID origin:origin kinds:kinds pending:pending];
  return YES;
}

- (void)chromePage:(id)page didWithdrawSitePermissionPrompt:(uint64_t)promptID {
  [self dismissSitePermissionPromptWithID:promptID];
}

- (void)webKitPage:(nullable BrowserWebKitPage *)page didUpdateDownload:(NSDictionary<NSString *, id> *)info {
  [self chromePage:page didUpdateDownload:info];
}

- (void)chromePage:(id)page didUpdateDownload:(NSDictionary<NSString *, id> *)info {
  NSString *tabID = page ? [self tabIDForWebKitPage:page] : nil;
  NSString *downloadID = info[@"id"];
  NSString *state = info[@"state"];
  const BOOL finished = [state isEqualToString:@"completed"] || [state isEqualToString:@"canceled"] ||
                        [state isEqualToString:@"interrupted"];
  NSString *profilePath = _webKitDownloadProfiles[downloadID];
  if (!profilePath && tabID) {
    profilePath = _tabRecords.at(ToStdString(tabID)).profileCachePath ?: _profileCachePath;
    if (!finished && [downloadID hasPrefix:@"webkit-"] && profilePath) {
      if (!_webKitDownloadProfiles) {
        _webKitDownloadProfiles = [NSMutableDictionary dictionary];
      }
      _webKitDownloadProfiles[downloadID] = profilePath;
    }
  } else if (!profilePath && page) {
    for (BrowserPeekSession *session in _peekSessions.objectEnumerator) {
      if (session.chromePage == page) {
        profilePath = session.profileCachePath;
        break;
      }
    }
  }
  if (finished) {
    [_webKitDownloadProfiles removeObjectForKey:downloadID];
  }
  // An unknown page must never write to the window's profile.
  if (!profilePath && _profileCachePath && !_usesEphemeralRequestContext) {
    return;
  }
  [self.delegate browserTabController:self
              didUpdateDownloadWithID:downloadID
                     profileCachePath:_usesEphemeralRequestContext || [profilePath isEqualToString:_profileCachePath]
                                          ? nil
                                          : profilePath
                             fileName:info[@"fileName"]
                            urlString:info[@"url"]
                             fullPath:[info[@"fullPath"] length] > 0 ? info[@"fullPath"] : nil
                        receivedBytes:[info[@"receivedBytes"] longLongValue]
                           totalBytes:[info[@"totalBytes"] longLongValue]
           currentSpeedBytesPerSecond:[info[@"currentSpeed"] longLongValue]
                        stateRawValue:state];

  // Keep the owner alive until the terminal event: subsequent progress still comes through its delegate.
  if (!finished || !tabID) {
    return;
  }
  NSString *source = info[@"url"];
  if (!source.length) {
    return;
  }
  // Leave the engine callback before closing its page. It may have been replaced or navigated in between.
  dispatch_async(dispatch_get_main_queue(), ^{
    auto it = self->_tabRecords.find(ToStdString(tabID));
    if (it == self->_tabRecords.end()) {
      return;
    }
    const TabRecord &record = it->second;
    id<BrowserPeerPage> peer = record.peerPage;
    if (peer != page || record.isClosing || !record.closeRequestID.empty() || record.navigationPending ||
        !record.hasIssuedNavigation || record.navigatedAgain || !record.engineBackURL.empty() ||
        record.latestURL != ToStdString(source) || peer.canGoBack || peer.canGoForward) {
      return;
    }
    // The visible address can still be the requested URL. Inspect committed history instead.
    NSArray<NSDictionary<NSString *, NSString *> *> *entries = peer.navigationEntries;
    NSString *address = entries.firstObject[@"url"];
    if (!entries || entries.count > 1 || (entries.count && !address) ||
        (address.length && ![address isEqualToString:@"about:blank"])) {
      return;
    }
    id<BrowserTabControllerDelegate> delegate = self.delegate;
    if ([delegate respondsToSelector:@selector(browserTabController:didDownloadWithoutPageInTabWithID:)]) {
      [delegate browserTabController:self didDownloadWithoutPageInTabWithID:tabID];
    }
  });
}

- (BOOL)retryTabCreationWithID:(NSString *)tabID urlString:(NSString *)urlString {
  auto it = _tabRecords.find(ToStdString(tabID));
  if (it == _tabRecords.end() || it->second.isClosing ||
      it->second.creationState != BrowserTabEngineCreationStateFailed) {
    return NO;
  }

  // A synchronous refusal never created a browser. Retain the logical ID and
  // selection, and admit exactly one new attempt from that terminal state.
  it->second.creationState = BrowserTabEngineCreationStateCreating;
  NSString *resolvedURLString =
      urlString.length > 0 ? [urlString copy] : @"about:blank";
  it->second.latestURL = ToStdString(resolvedURLString);
  it->second.navigationPending = true;
  it->second.initialNavigationEnabled = false;
  it->second.hasIssuedNavigation = false;
  [self startBrowserCreationForTabID:tabID];
  return YES;
}

- (void)startBrowserCreationForTabID:(NSString *)tabID {
  if (BrowserUsesWebKitEngine()) {
    [self startWebKitPageForTabID:tabID page:nil];
  } else {
    [self startChromePageForTabID:tabID page:nil];
  }
}

- (void)acknowledgeTabReadyWithID:(NSString *)tabID {
  auto it = _tabRecords.find(ToStdString(tabID));
  if (it == _tabRecords.end() ||
      (it->second.isClosing && it->second.closeRequestID.empty()) ||
      it->second.creationState != BrowserTabEngineCreationStateReady) {
    return;
  }

  // Preserve the ready handshake during a cancelable close; navigation itself
  // stays suspended until cancellation clears isClosing.
  it->second.initialNavigationEnabled = true;
  [self scheduleNavigationForTabID:tabID];
}

// The shown tab's page is gone and the model selects the next tab only on its next turn of the main queue. The
// tab it will select shows now, in the same pass, as a switch does; without one, the other Spaces' pages kept
// drawn below stay hidden until the model selects, so none of them flashes in its place.
- (void)showSuccessorOfClosedActiveTabWithID:(NSString *)tabID {
  id<BrowserTabControllerDelegate> delegate = self.delegate;
  NSString *next = nil;
  if ([delegate respondsToSelector:@selector(browserTabController:tabIDToShowAfterClosingTabWithID:)]) {
    next = [delegate browserTabController:self tabIDToShowAfterClosingTabWithID:tabID];
  }
  if (next.length > 0 && _tabRecords.find(ToStdString(next)) != _tabRecords.end()) {
    _activeTabID = [next copy];
    _activeTabClosedAwaitingSelection = NO;
    return;
  }
  _activeTabID = nil;
  _activeTabClosedAwaitingSelection = YES;
}

- (void)selectTabWithID:(NSString *)tabID {
  _activeTabID = [tabID copy];
  _activeTabClosedAwaitingSelection = NO;
  [self updateBrowserVisibility];
}

- (void)setVisibleTabLayoutWithTabIDs:(NSArray<NSString *> *)tabIDs
                             vertical:(BOOL)vertical
                            fractions:(NSArray<NSNumber *> *)fractions
                      developerTabIDs:(NSSet<NSString *> *)developerTabIDs {
  NSArray<NSString *> *nextTabIDs = tabIDs.count >= 2 ? [tabIDs copy] : nil;
  NSArray<NSNumber *> *nextFractions =
      fractions.count == nextTabIDs.count ? [fractions copy] : nil;
  if ((_visibleLayoutTabIDs == nextTabIDs ||
       [_visibleLayoutTabIDs isEqualToArray:nextTabIDs]) &&
      _visibleLayoutVertical == vertical &&
      [_developerPaneTabIDs isEqualToSet:developerTabIDs] &&
      (_visibleLayoutFractions == nextFractions ||
       [_visibleLayoutFractions isEqualToArray:nextFractions])) {
    return;
  }
  _visibleLayoutTabIDs = nextTabIDs;
  _developerPaneTabIDs = [developerTabIDs copy];
  _visibleLayoutVertical = vertical;
  _visibleLayoutFractions = nextFractions;
  // Layout changes never move keyboard focus; selection does that.
  [self updateBrowserVisibilityFocusingActiveTab:NO];
}

// Tabs shown in this window, in pane order. Outside a split, or when fewer
// than two panes have a live engine, only the active tab is shown.
- (std::vector<std::string>)visiblePaneKeys {
  std::vector<std::string> keys;
  if (_activeTabID == nil) {
    // A directional command in an empty Space has two panes and no engine tab.
    if (_visibleLayoutTabIDs.count == 2 &&
        [_visibleLayoutTabIDs containsObject:BrowserSplitPaneLayout.placeholderTabID] &&
        [_visibleLayoutTabIDs containsObject:BrowserSplitPaneLayout.emptyAnchorTabID]) {
      for (NSString *tabID in _visibleLayoutTabIDs) {
        keys.push_back(ToStdString(tabID));
      }
    }
    return keys;
  }
  if ([_visibleLayoutTabIDs containsObject:_activeTabID]) {
    for (NSString *tabID in _visibleLayoutTabIDs) {
      // Add Split View's empty pane: laid out, with no page in it.
      if ([tabID isEqualToString:BrowserSplitPaneLayout.placeholderTabID] ||
          [tabID isEqualToString:BrowserSplitPaneLayout.emptyAnchorTabID]) {
        keys.push_back(ToStdString(tabID));
        continue;
      }
      auto it = _tabRecords.find(ToStdString(tabID));
      if (it != _tabRecords.end() && !it->second.isClosing &&
          PageViewForRecord(it->second) != nil) {
        keys.push_back(it->first);
      }
    }
  }
  if (keys.size() < 2) {
    keys.assign(1, ToStdString(_activeTabID));
  }
  // A page in fullscreen fills the host alone.
  const std::string fullscreenKey = ToStdString(_pageFullscreenTabID);
  if (_pageFullscreenTabID != nil &&
      std::find(keys.begin(), keys.end(), fullscreenKey) != keys.end()) {
    keys.assign(1, fullscreenKey);
  }
  return keys;
}

- (BOOL)isVisiblePaneTabID:(NSString *)tabID {
  const std::string key = ToStdString(tabID);
  for (const auto &visible : [self visiblePaneKeys]) {
    if (visible == key) {
      return YES;
    }
  }
  return NO;
}

- (void)layoutVisiblePanes:(const std::vector<std::string> &)keys {
  BrowserTabHostView *hostView = _hostView;
  if (hostView == nil || keys.size() < 2) {
    _splitFocusRing.hidden = YES;
    [self hideSplitDividersFromIndex:0];
    [self reportSplitPaneTabIDs:@[] frames:@[]];
  }
  std::map<std::string, NSRect> devToolsPanes;
  if (hostView == nil || keys.empty()) {
    [_pageBackdrop hide];
    [self layoutDockedDevToolsInPanes:devToolsPanes split:NO];
    return;
  }
  if (keys.size() == 1) {
    auto it = _tabRecords.find(keys.front());
    NSView *pageView = it != _tabRecords.end() ? PageViewForRecord(it->second) : nil;
    if (pageView != nil) {
      if ([self showsDockedDevToolsForKey:keys.front()]) {
        const NSRect pane = hostView.bounds;
        devToolsPanes[keys.front()] = pane;
        SyncPageViewFrameInRect(pageView, [self pageFrameBesideDevToolsInPane:pane]);
      } else {
        SyncPageViewFrame(hostView, pageView);
      }
    }
    if (pageView != nil && !pageView.hidden && pageView.superview == hostView) {
      [_pageBackdrop showBelowPageView:pageView
                            inHostView:hostView
                              tabColor:it->second.pageBackgroundColor
                             URLString:ToNSString(it->second.latestURL)];
    } else {
      [_pageBackdrop hide];
    }
    [self layoutDockedDevToolsInPanes:devToolsPanes split:NO];
    return;
  }
  // Split View shows the host between its panes; the panes draw their own pages.
  [_pageBackdrop hide];
  NSMutableArray<NSNumber *> *fractions = [NSMutableArray array];
  if (_visibleLayoutFractions.count == _visibleLayoutTabIDs.count) {
    for (NSUInteger index = 0; index < _visibleLayoutTabIDs.count; index++) {
      if (std::find(keys.begin(), keys.end(),
                    ToStdString(_visibleLayoutTabIDs[index])) != keys.end()) {
        [fractions addObject:_visibleLayoutFractions[index]];
      }
    }
  }
  NSArray<NSValue *> *frames =
      [BrowserSplitPaneLayout paneFramesInBounds:hostView.bounds
                                           count:(NSInteger)keys.size()
                                        vertical:_visibleLayoutVertical
                                       fractions:fractions
                                         flipped:hostView.isFlipped];
  [self layoutSplitDividersInHostView:hostView
                          paneFrames:frames
                                keys:keys];
  // The empty pane Add Split View shows is the focused one while it is open.
  const std::string placeholderKey = ToStdString(BrowserSplitPaneLayout.placeholderTabID);
  const std::string activeKey =
      std::find(keys.begin(), keys.end(), placeholderKey) != keys.end() ? placeholderKey
                                                                         : ToStdString(_activeTabID);
  const BOOL ringEnabled = BrowserSplitPaneLayout.showsFocusRing;
  BOOL showsFocusRing = NO;
  NSMutableArray<NSString *> *paneTabIDs = [NSMutableArray array];
  for (size_t index = 0; index < keys.size() && index < frames.count; index++) {
    [paneTabIDs addObject:ToNSString(keys[index])];
    auto it = _tabRecords.find(keys[index]);
    if (it != _tabRecords.end()) {
      NSRect pane = [BrowserSplitPaneLayout
          webContentFrameForPaneFrame:frames[index].rectValue
                              flipped:hostView.isFlipped
                            developer:[_developerPaneTabIDs containsObject:paneTabIDs.lastObject]];
      if ([self showsDockedDevToolsForKey:keys[index]]) {
        devToolsPanes[keys[index]] = pane;
        pane = [self pageFrameBesideDevToolsInPane:pane];
      }
      SyncPageViewPaneFrame(PageViewForRecord(it->second), pane);
    }
    if (ringEnabled && keys[index] == activeKey) {
      [self showSplitFocusRingInHostView:hostView frame:frames[index].rectValue];
      showsFocusRing = YES;
    }
  }
  if (!showsFocusRing) {
    _splitFocusRing.hidden = YES;
  }
  [self layoutDockedDevToolsInPanes:devToolsPanes split:YES];
  [self reportSplitPaneTabIDs:paneTabIDs frames:frames];
}

#pragma mark - Docked Developer Tools

// The Chrome engine shows Developer Tools in a window of their own. The window that appears
// after a request becomes a borderless child laid out beside the tab's page.
- (void)expectDevToolsForTabID:(NSString *)tabID {
  // Undocked tools keep the window the engine opens.
  if (tabID == nil || _dockedDevTools[tabID] != nil ||
      BrowserDevToolsDockMenu.currentSide == BrowserDevToolsDockSideWindow) {
    return;
  }
  _pendingDevToolsTabID = [tabID copy];
  _windowsBeforeDevTools = [NSSet setWithArray:NSApp.windows];
  [self findDevToolsWindowForRequest:++_devToolsRequest attempt:0];
}

- (void)findDevToolsWindowForRequest:(NSUInteger)request attempt:(int)attempt {
  if (request != _devToolsRequest || _pendingDevToolsTabID == nil) {
    return;
  }
  for (NSWindow *window in NSApp.windows) {
    if ([_windowsBeforeDevTools containsObject:window] || !IsUndockedEngineToolsWindow(window)) {
      continue;
    }
    NSString *tabID = _pendingDevToolsTabID;
    _pendingDevToolsTabID = nil;
    _windowsBeforeDevTools = nil;
    [self dockDevToolsWindow:window forTabID:tabID];
    return;
  }
  if (attempt >= 150) {
    _pendingDevToolsTabID = nil;
    _windowsBeforeDevTools = nil;
    return;
  }
  __weak BrowserTabController *weakSelf = self;
  dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 20 * NSEC_PER_MSEC), dispatch_get_main_queue(), ^{
    [weakSelf findDevToolsWindowForRequest:request attempt:attempt + 1];
  });
}

- (void)dockDevToolsWindow:(NSWindow *)window forTabID:(NSString *)tabID {
  if (_tabRecords.find(ToStdString(tabID)) == _tabRecords.end() || _hostView.window == nil ||
      [DockedDevToolsWindows() containsObject:window]) {
    return;
  }
  [DockedDevToolsWindows() addObject:window];
  WatchDockedDevToolsClicks();
  if (_dockedDevTools == nil) {
    _dockedDevTools = [NSMutableDictionary dictionary];
    _dockedDevToolsObservers = [NSMutableDictionary dictionary];
    _dockedDevToolsHandles = [NSMutableDictionary dictionary];
  }
  // The engine's frame view always draws a title bar; a full-size content
  // view under a hidden one leaves only the tools.
  window.styleMask = NSWindowStyleMaskBorderless | NSWindowStyleMaskFullSizeContentView;
  window.titlebarAppearsTransparent = YES;
  window.titleVisibility = NSWindowTitleHidden;
  for (NSView *view in window.contentView.superview.subviews) {
    if ([NSStringFromClass(view.class) isEqualToString:@"NSTitlebarContainerView"]) {
      view.hidden = YES;
    }
  }
  window.hasShadow = NO;
  window.opaque = NO;
  window.backgroundColor = NSColor.clearColor;
  window.excludedFromWindowsMenu = YES;
  // In place at once, without the zoom a new window shows with.
  window.animationBehavior = NSWindowAnimationBehaviorNone;
  NSView *frameView = window.contentView.superview;
  BrowserSplitDividerView *handle = [self dockedDevToolsHandleForTabID:tabID];
  handle.frame = NSMakeRect(0, 0, kDockedDevToolsHandleWidth, NSHeight(frameView.bounds));
  handle.autoresizingMask = NSViewHeightSizable | NSViewMaxXMargin;
  [frameView addSubview:handle positioned:NSWindowAbove relativeTo:nil];

  __weak BrowserTabController *weakSelf = self;
  __weak NSWindow *weakWindow = window;
  NSString *key = [tabID copy];
  NSNotificationCenter *center = NSNotificationCenter.defaultCenter;
  id closeObserver = [center addObserverForName:NSWindowWillCloseNotification
                                         object:window
                                          queue:nil
                                     usingBlock:^(NSNotification *) {
    [weakSelf forgetDockedDevToolsForTabID:key];
  }];
  // The browser window stays main while the tools have the keyboard, so it
  // still looks active, as one window would.
  id mainObserver = [center addObserverForName:NSWindowDidBecomeMainNotification
                                        object:window
                                         queue:nil
                                    usingBlock:^(NSNotification *) {
    dispatch_async(dispatch_get_main_queue(), ^{
      [weakWindow.parentWindow makeMainWindow];
    });
  }];
  _dockedDevTools[key] = window;
  _dockedDevToolsObservers[key] = @[ closeObserver, mainObserver ];
  [self syncBrowserFrames];
  // The tools were main before they were found.
  if (window.isMainWindow) {
    [window.parentWindow makeMainWindow];
  }
}

// Tools the engine opens without a request dock as well: the Chrome engine's
// own page menu opens them with its Inspect, and tools can come after a request
// stopped waiting. They dock beside the page on screen in this window whose
// address their title names, once their frontend has loaded and set it.
- (void)watchUnrequestedDevTools {
  _unrequestedDevTools = [NSHashTable weakObjectsHashTable];
  __weak BrowserTabController *weakSelf = self;
  void (^shown)(NSNotification *) = ^(NSNotification *notification) {
    [weakSelf considerUnrequestedDevToolsWindow:notification.object attempt:0];
  };
  NSNotificationCenter *center = NSNotificationCenter.defaultCenter;
  // The engine shows them as a key window, or behind (a copy started with --no-activate).
  [center addObserverForName:NSWindowDidBecomeKeyNotification object:nil queue:nil usingBlock:shown];
  [center addObserverForName:NSWindowDidChangeOcclusionStateNotification object:nil queue:nil usingBlock:shown];
  // Tools that opened in a window of their own dock when a side is chosen again; docked tools show their own close
  // button.
  [center addObserverForName:@"BrowserDevToolsDockSideDidChange"
                      object:nil
                       queue:NSOperationQueue.mainQueue
                  usingBlock:^(NSNotification *) {
    Class<BrowserChromeEngine> engine = BrowserUsesChromium() ? BrowserChromeEngineClass() : nil;
    if ([(Class)engine respondsToSelector:@selector(setDevToolsDockSide:)]) {
      [engine setDevToolsDockSide:BrowserDevToolsDockMenu.currentSide];
    }
    for (NSWindow *window in NSApp.windows) {
      [weakSelf considerUnrequestedDevToolsWindow:window attempt:0];
    }
  }];
}

- (void)considerUnrequestedDevToolsWindow:(NSWindow *)window attempt:(int)attempt {
  if (![window isKindOfClass:NSWindow.class] || !IsUndockedEngineToolsWindow(window) || _hostView.window == nil ||
      BrowserDevToolsDockMenu.currentSide == BrowserDevToolsDockSideWindow) {
    [_unrequestedDevTools removeObject:window];
    return;
  }
  if (attempt == 0) {
    if ([_unrequestedDevTools containsObject:window]) {
      return;
    }
    [_unrequestedDevTools addObject:window];
  }
  // A request waiting for its tools takes them itself.
  NSString *tabID = _pendingDevToolsTabID == nil ? [self visibleTabIDInspectedByDevToolsTitled:window.title] : nil;
  if (tabID != nil && _dockedDevTools[tabID] == nil) {
    [_unrequestedDevTools removeObject:window];
    [self dockDevToolsWindow:window forTabID:tabID];
    return;
  }
  if (attempt >= 150) {
    [_unrequestedDevTools removeObject:window];
    return;
  }
  __weak BrowserTabController *weakSelf = self;
  __weak NSWindow *weakWindow = window;
  dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 20 * NSEC_PER_MSEC), dispatch_get_main_queue(), ^{
    NSWindow *tools = weakWindow;
    if (tools != nil) {
      [weakSelf considerUnrequestedDevToolsWindow:tools attempt:attempt + 1];
    }
  });
}

// The tab on screen in this window whose page a tools window's title names.
- (NSString *)visibleTabIDInspectedByDevToolsTitled:(NSString *)title {
  if (title.length == 0) {
    return nil;
  }
  for (const auto &key : [self visiblePaneKeys]) {
    auto it = _tabRecords.find(key);
    if (it != _tabRecords.end() && it->second.closeRequestID.empty() &&
        [BrowserDevToolsWindowTitle title:title inspectsURLString:ToNSString(it->second.latestURL)]) {
      return ToNSString(key);
    }
  }
  return nil;
}

// Docked tools become a window of their own again, beside the browser window.
- (void)undockAllDevTools {
  for (NSString *tabID in _dockedDevTools.allKeys) {
    NSWindow *window = _dockedDevTools[tabID];
    for (id observer in _dockedDevToolsObservers[tabID]) {
      [NSNotificationCenter.defaultCenter removeObserver:observer];
    }
    NSWindow *parent = window.parentWindow;
    [parent removeChildWindow:window];
    [_dockedDevToolsHandles[tabID] removeFromSuperview];
    [_dockedDevToolsHandles removeObjectForKey:tabID];
    [_dockedDevToolsObservers removeObjectForKey:tabID];
    [_dockedDevTools removeObjectForKey:tabID];
    [DockedDevToolsWindows() removeObject:window];
    window.styleMask = NSWindowStyleMaskTitled | NSWindowStyleMaskClosable | NSWindowStyleMaskMiniaturizable |
                       NSWindowStyleMaskResizable;
    for (NSView *view in window.contentView.superview.subviews) {
      if ([NSStringFromClass(view.class) isEqualToString:@"NSTitlebarContainerView"]) {
        view.hidden = NO;
      }
    }
    window.titleVisibility = NSWindowTitleVisible;
    window.titlebarAppearsTransparent = NO;
    window.hasShadow = YES;
    window.opaque = YES;
    window.backgroundColor = NSColor.windowBackgroundColor;
    window.excludedFromWindowsMenu = NO;
    CALayer *layer = window.contentView.superview.layer;
    layer.cornerRadius = 0;
    layer.masksToBounds = NO;
    NSRect frame = NSMakeRect(0, 0, 800, 600);
    if (parent != nil) {
      frame.origin = NSMakePoint(NSMidX(parent.frame) - 400, NSMidY(parent.frame) - 300);
    }
    [window setFrame:frame display:YES];
    [window makeKeyAndOrderFront:nil];
  }
}

- (void)forgetDockedDevToolsForTabID:(NSString *)tabID {
  NSWindow *window = _dockedDevTools[tabID];
  if (window == nil) {
    return;
  }
  for (id observer in _dockedDevToolsObservers[tabID]) {
    [NSNotificationCenter.defaultCenter removeObserver:observer];
  }
  // Closed tools hand the keyboard back to their page.
  NSWindow *parent = window.parentWindow;
  if (window.isKeyWindow && parent != nil) {
    dispatch_async(dispatch_get_main_queue(), ^{
      [parent makeKeyAndOrderFront:nil];
    });
  }
  [parent removeChildWindow:window];
  [DockedDevToolsWindows() removeObject:window];
  [ClosedDevToolsWindows() addObject:window];
  [_dockedDevTools removeObjectForKey:tabID];
  [_dockedDevToolsObservers removeObjectForKey:tabID];
  [_dockedDevToolsHandles[tabID] removeFromSuperview];
  [_dockedDevToolsHandles removeObjectForKey:tabID];
  [self syncBrowserFrames];
}

// The handle lies along the tools' edge that faces the page.
- (void)placeDockedDevToolsHandleForTabID:(NSString *)tabID inWindow:(NSWindow *)devTools {
  BrowserSplitDividerView *handle = _dockedDevToolsHandles[tabID];
  NSView *frameView = devTools.contentView.superview;
  if (handle == nil || frameView == nil) {
    return;
  }
  const NSRect bounds = frameView.bounds;
  const CGFloat size = kDockedDevToolsHandleWidth;
  switch (BrowserDevToolsDockMenu.currentSide) {
    case BrowserDevToolsDockSideBottom:
      handle.isVerticalSplit = YES;
      handle.frame = NSMakeRect(0, frameView.isFlipped ? 0 : NSHeight(bounds) - size, NSWidth(bounds), size);
      handle.autoresizingMask = NSViewWidthSizable | (frameView.isFlipped ? NSViewMaxYMargin : NSViewMinYMargin);
      break;
    case BrowserDevToolsDockSideLeft:
      handle.isVerticalSplit = NO;
      handle.frame = NSMakeRect(NSWidth(bounds) - size, 0, size, NSHeight(bounds));
      handle.autoresizingMask = NSViewHeightSizable | NSViewMinXMargin;
      break;
    default:
      handle.isVerticalSplit = NO;
      handle.frame = NSMakeRect(0, 0, size, NSHeight(bounds));
      handle.autoresizingMask = NSViewHeightSizable | NSViewMaxXMargin;
      break;
  }
}

// Dragging the tools' edge sets their share of every pane; a double click
// gives them their first share again.
- (BrowserSplitDividerView *)dockedDevToolsHandleForTabID:(NSString *)tabID {
  BrowserSplitDividerView *handle = _dockedDevToolsHandles[tabID];
  if (handle != nil) {
    return handle;
  }
  handle = [[BrowserSplitDividerView alloc] initWithFrame:NSZeroRect];
  handle.showsGrip = NO;
  __weak BrowserTabController *weakSelf = self;
  __weak BrowserSplitDividerView *weakHandle = handle;
  handle.onDrag = ^(NSPoint point) {
    [weakSelf dragDockedDevToolsHandle:weakHandle toPoint:point];
  };
  handle.onReset = ^{
    gDockedDevToolsFraction = kDockedDevToolsDefaultFraction;
    [weakSelf syncBrowserFrames];
  };
  // A right click on the edge docks the tools to another side.
  handle.contextMenuProvider = ^NSMenu * {
    return [BrowserDevToolsDockMenu menu];
  };
  if (_dockSideObserver == nil) {
    _dockSideObserver = [NSNotificationCenter.defaultCenter
        addObserverForName:@"BrowserDevToolsDockSideDidChange"
                    object:nil
                     queue:NSOperationQueue.mainQueue
                usingBlock:^(NSNotification *) {
      if (BrowserDevToolsDockMenu.currentSide == BrowserDevToolsDockSideWindow) {
        [weakSelf undockAllDevTools];
      }
      [weakSelf syncBrowserFrames];
    }];
  }
  _dockedDevToolsHandles[tabID] = handle;
  return handle;
}

- (void)dragDockedDevToolsHandle:(BrowserSplitDividerView *)handle toPoint:(NSPoint)point {
  NSString *tabID = [_dockedDevToolsHandles allKeysForObject:handle].firstObject;
  NSWindow *devTools = handle.window;
  BrowserTabHostView *hostView = _hostView;
  NSWindow *parent = hostView.window;
  if (tabID == nil || devTools == nil || parent == nil) {
    return;
  }
  // The pane runs from the page's left edge to the tools' right edge.
  const std::vector<std::string> keys = [self visiblePaneKeys];
  auto it = _tabRecords.find(ToStdString(tabID));
  NSView *pageView = it == _tabRecords.end() ? nil : PageViewForRecord(it->second);
  if (pageView == nil) {
    return;
  }
  const NSPoint onScreen = [devTools convertPointToScreen:[handle.superview convertPoint:point toView:nil]];
  point = [hostView convertPoint:[parent convertPointFromScreen:onScreen] fromView:nil];
  const NSRect toolsInWindow = [parent convertRectFromScreen:devTools.frame];
  const NSRect tools = [hostView convertRect:toolsInWindow fromView:nil];
  const NSRect page = pageView.frame;
  // The pane runs from the page's far edge to the tools' far edge.
  CGFloat fraction = 0;
  switch (BrowserDevToolsDockMenu.currentSide) {
    case BrowserDevToolsDockSideBottom: {
      const CGFloat paneHeight = NSHeight(NSUnionRect(tools, page));
      if (paneHeight <= 0) {
        return;
      }
      fraction = hostView.isFlipped ? (NSMaxY(tools) - point.y) / paneHeight : (point.y - NSMinY(tools)) / paneHeight;
      break;
    }
    case BrowserDevToolsDockSideLeft: {
      const CGFloat paneWidth = NSMaxX(page) - NSMinX(tools);
      if (paneWidth <= 0) {
        return;
      }
      fraction = (point.x - NSMinX(tools)) / paneWidth;
      break;
    }
    default: {
      const CGFloat paneWidth = NSMaxX(tools) - NSMinX(page);
      if (paneWidth <= 0) {
        return;
      }
      fraction = (NSMaxX(tools) - point.x) / paneWidth;
      break;
    }
  }
  gDockedDevToolsFraction = MIN(MAX(fraction, 0.0), 1.0);
  [self layoutVisiblePanes:keys];
}

- (BOOL)showsDockedDevToolsForKey:(const std::string &)key {
  return _pageFullscreenTabID == nil && _dockedDevTools[ToNSString(key)] != nil;
}

- (NSRect)pageFrameBesideDevToolsInPane:(NSRect)pane {
  return PageRectBesideDockedDevTools(pane, _hostView.isFlipped);
}

// Shows the tools of tabs on screen at the right of their pane and puts the
// others away. A window not on screen yet, or minimized, keeps them as they are.
// In a split they stay inside the focused pane's border and round its bottom
// corner like the page.
- (void)layoutDockedDevToolsInPanes:(const std::map<std::string, NSRect> &)panes split:(BOOL)split {
  if (_dockedDevTools.count == 0) {
    return;
  }
  BrowserTabHostView *hostView = _hostView;
  NSWindow *parent = hostView.window;
  if (parent != nil && !parent.isVisible) {
    return;
  }
  for (NSString *tabID in _dockedDevTools.allKeys) {
    NSWindow *devTools = _dockedDevTools[tabID];
    auto pane = panes.find(ToStdString(tabID));
    if (pane == panes.end() || parent == nil) {
      [devTools.parentWindow removeChildWindow:devTools];
      if (devTools.isVisible) {
        [devTools orderOut:nil];
      }
      continue;
    }
    const NSRect paneFrame = pane->second;
    NSRect inHost = DockedDevToolsRectInPane(paneFrame, hostView.isFlipped);
    const CGFloat ring = BrowserSplitPaneLayout.focusRingWidth;
    if (split && [tabID isEqualToString:_activeTabID] && BrowserSplitPaneLayout.showsFocusRing) {
      // The tools keep off the focused pane's ring along the pane's outer edges: its bottom, and its left or right
      // as the tools sit there (both at the bottom).
      inHost.size.height -= ring;
      if (!hostView.isFlipped) {
        inHost.origin.y += ring;
      }
      switch (BrowserDevToolsDockMenu.currentSide) {
        case BrowserDevToolsDockSideLeft:
          inHost.origin.x += ring;
          inHost.size.width -= ring;
          break;
        case BrowserDevToolsDockSideBottom:
          inHost.origin.x += ring;
          inHost.size.width -= ring * 2;
          break;
        default:
          inHost.size.width -= ring;
          break;
      }
    }
    const NSRect inWindow = [hostView convertRect:inHost toView:nil];
    // A page moved off the window, as beside a Library that takes it, shows no tools: a child window is not
    // clipped to its parent and would stand beside it.
    if (!NSIntersectsRect(inWindow, parent.contentView.frame)) {
      if (devTools.isVisible) {
        [devTools orderOut:nil];
      }
      continue;
    }
    const NSRect onScreen = [parent convertRectToScreen:inWindow];
    if (!NSEqualRects(devTools.frame, onScreen)) {
      [devTools setFrame:onScreen display:YES];
    }
    [self roundDockedDevTools:devTools frameInWindow:inWindow split:split];
    [self placeDockedDevToolsHandleForTabID:tabID inWindow:devTools];
    if (devTools.parentWindow != parent) {
      [devTools.parentWindow removeChildWindow:devTools];
      [parent addChildWindow:devTools ordered:NSWindowAbove];
    }
    if (!devTools.isVisible) {
      [devTools orderWindow:NSWindowAbove relativeTo:parent.windowNumber];
    }
  }
}

// The tools round the corners they share with the page viewport, which clips
// the page but not another window.
- (void)roundDockedDevTools:(NSWindow *)devTools frameInWindow:(NSRect)frame split:(BOOL)split {
  CALayer *clipLayer = nil;
  NSRect clip = NSZeroRect;
  for (NSView *view = _hostView; view != nil; view = view.superview) {
    if (view.layer.masksToBounds && view.layer.cornerRadius > 0) {
      clipLayer = view.layer;
      clip = [view convertRect:view.bounds toView:nil];
      break;
    }
  }
  NSView *frameView = devTools.contentView.superview;
  frameView.wantsLayer = YES;
  CALayer *layer = frameView.layer;
  CACornerMask corners = 0;
  CGFloat radius = clipLayer.cornerRadius;
  if (split) {
    // The pane's bottom corners the tools share: its bottom left or right as the tools sit there, both at the bottom.
    switch (BrowserDevToolsDockMenu.currentSide) {
      case BrowserDevToolsDockSideLeft:
        corners = LayerCornerAt(layer, NO, NO);
        break;
      case BrowserDevToolsDockSideBottom:
        corners = LayerCornerAt(layer, NO, NO) | LayerCornerAt(layer, NO, YES);
        break;
      default:
        corners = LayerCornerAt(layer, NO, YES);
        break;
    }
    radius = BrowserSplitPaneLayout.paneCornerRadius;
  } else if (clipLayer != nil) {
    for (int corner = 0; corner < 4; corner++) {
      const BOOL top = corner < 2;
      const BOOL right = corner % 2 == 1;
      const BOOL alongX = right ? fabs(NSMaxX(frame) - NSMaxX(clip)) < 1 : fabs(NSMinX(frame) - NSMinX(clip)) < 1;
      const BOOL alongY = top ? fabs(NSMaxY(frame) - NSMaxY(clip)) < 1 : fabs(NSMinY(frame) - NSMinY(clip)) < 1;
      if (alongX && alongY && (clipLayer.maskedCorners & LayerCornerAt(clipLayer, top, right))) {
        corners |= LayerCornerAt(layer, top, right);
      }
    }
  }
  if (corners == 0) {
    radius = 0;
  }
  if (layer.cornerRadius == radius && layer.maskedCorners == corners) {
    return;
  }
  [CATransaction begin];
  [CATransaction setDisableActions:YES];
  layer.cornerRadius = radius;
  layer.cornerCurve = kCACornerCurveContinuous;
  layer.maskedCorners = corners;
  layer.masksToBounds = corners != 0;
  [CATransaction commit];
}

// The pane bars follow every layout, including a live divider drag, so the
// delegate hears frames synchronously and only when they change.
- (void)reportSplitPaneTabIDs:(NSArray<NSString *> *)tabIDs
                       frames:(NSArray<NSValue *> *)frames {
  if ([_reportedSplitPaneTabIDs isEqualToArray:tabIDs] &&
      [_reportedSplitPaneFrames isEqualToArray:frames]) {
    return;
  }
  _reportedSplitPaneTabIDs = [tabIDs copy];
  _reportedSplitPaneFrames = [frames copy];
  id<BrowserTabControllerDelegate> delegate = self.delegate;
  if ([delegate respondsToSelector:@selector(browserTabController:didLayoutSplitPanesWithTabIDs:frames:)]) {
    [delegate browserTabController:self didLayoutSplitPanesWithTabIDs:tabIDs frames:frames];
  }
}

// Dividers sit in the gaps above the pane views. They only resize when every
// pane of the split has a live engine, because the fractions name all panes.
- (void)layoutSplitDividersInHostView:(BrowserTabHostView *)hostView
                           paneFrames:(NSArray<NSValue *> *)paneFrames
                                 keys:(const std::vector<std::string> &)keys {
  if (keys.size() != _visibleLayoutTabIDs.count) {
    [self hideSplitDividersFromIndex:0];
    return;
  }
  NSArray<NSValue *> *frames =
      [BrowserSplitPaneLayout dividerFramesBetweenPaneFrames:paneFrames
                                                    vertical:_visibleLayoutVertical];
  if (_splitDividers == nil) {
    _splitDividers = [NSMutableArray array];
  }
  NSInteger topPaneIndex = -1;
  for (const auto &key : keys) {
    auto it = _tabRecords.find(key);
    NSView *paneView = it == _tabRecords.end() ? nil : PageViewForRecord(it->second);
    NSUInteger index = paneView == nil ? NSNotFound
                                       : [hostView.subviews indexOfObjectIdenticalTo:paneView];
    if (index != NSNotFound) {
      topPaneIndex = MAX(topPaneIndex, (NSInteger)index);
    }
  }
  __weak BrowserTabController *weakSelf = self;
  for (NSUInteger index = 0; index < frames.count; index++) {
    if (index >= _splitDividers.count) {
      BrowserSplitDividerView *divider =
          [[BrowserSplitDividerView alloc] initWithFrame:NSZeroRect];
      __weak BrowserSplitDividerView *weakDivider = divider;
      divider.onDrag = ^(NSPoint point) {
        [weakSelf dragSplitDividerAtIndex:weakDivider.index toPoint:point];
      };
      divider.onDragEnd = ^{
        [weakSelf finishSplitDividerDrag];
      };
      divider.onReset = ^{
        [weakSelf equalizeSplitPanesAroundDividerAtIndex:weakDivider.index];
      };
      [_splitDividers addObject:divider];
    }
    BrowserSplitDividerView *divider = _splitDividers[index];
    divider.index = (NSInteger)index;
    divider.isVerticalSplit = _visibleLayoutVertical;
    // Browser views created later are added above, so keep dividers on top.
    NSUInteger currentIndex = divider.superview == hostView
                                  ? [hostView.subviews indexOfObjectIdenticalTo:divider]
                                  : NSNotFound;
    if (currentIndex == NSNotFound || (NSInteger)currentIndex < topPaneIndex) {
      [hostView addSubview:divider positioned:NSWindowAbove relativeTo:nil];
    }
    if (!NSEqualRects(divider.frame, frames[index].rectValue)) {
      divider.frame = frames[index].rectValue;
    }
    divider.hidden = NO;
  }
  [self hideSplitDividersFromIndex:frames.count];
}

- (void)hideSplitDividersFromIndex:(NSUInteger)start {
  for (NSUInteger index = start; index < _splitDividers.count; index++) {
    _splitDividers[index].hidden = YES;
  }
}

// Live resize keeps the new sizes local until the drag ends, so the model and
// session store see one change per drag.
- (void)dragSplitDividerAtIndex:(NSInteger)index toPoint:(NSPoint)point {
  BrowserTabHostView *hostView = _hostView;
  if (hostView == nil || _visibleLayoutTabIDs.count < 2) {
    return;
  }
  NSArray<NSNumber *> *fractions =
      [BrowserSplitPaneLayout fractionsMovingDivider:index
                                             toPoint:point
                                            inBounds:hostView.bounds
                                               count:(NSInteger)_visibleLayoutTabIDs.count
                                            vertical:_visibleLayoutVertical
                                             flipped:hostView.isFlipped
                                           fractions:_visibleLayoutFractions ?: @[]];
  if (fractions == nil || [fractions isEqualToArray:_visibleLayoutFractions]) {
    return;
  }
  _visibleLayoutFractions = fractions;
  _splitDividerMoved = YES;
  [self layoutVisiblePanes:[self visiblePaneKeys]];
}

- (void)finishSplitDividerDrag {
  if (!_splitDividerMoved) {
    return;
  }
  _splitDividerMoved = NO;
  [self reportSplitPaneSizes];
}

// A double click makes the divider's two neighbors equal.
- (void)equalizeSplitPanesAroundDividerAtIndex:(NSInteger)index {
  NSArray<NSNumber *> *fractions = [BrowserSplitPaneLayout
      fractionsEqualizingNeighborsOfDivider:index
                                      count:(NSInteger)_visibleLayoutTabIDs.count
                                  fractions:_visibleLayoutFractions ?: @[]];
  if (fractions == nil) {
    return;
  }
  _visibleLayoutFractions = fractions;
  [self layoutVisiblePanes:[self visiblePaneKeys]];
  [self reportSplitPaneSizes];
}

- (void)reportSplitPaneSizes {
  id<BrowserTabControllerDelegate> delegate = self.delegate;
  if (_visibleLayoutTabIDs.count < 2 || _visibleLayoutFractions.count != _visibleLayoutTabIDs.count ||
      ![delegate respondsToSelector:@selector(browserTabController:didResizeSplitWithTabIDs:fractions:)]) {
    return;
  }
  [delegate browserTabController:self
        didResizeSplitWithTabIDs:_visibleLayoutTabIDs
                       fractions:_visibleLayoutFractions];
}

- (void)showSplitFocusRingInHostView:(BrowserTabHostView *)hostView
                               frame:(NSRect)frame {
  if (_splitFocusRing == nil) {
    _splitFocusRing = [[BrowserSplitFocusRingView alloc] initWithFrame:frame];
  }
  // Browser views created later are added above it, so keep it on top.
  if (_splitFocusRing.superview != hostView ||
      hostView.subviews.lastObject != _splitFocusRing) {
    [hostView addSubview:_splitFocusRing
              positioned:NSWindowAbove
              relativeTo:nil];
  }
  if (!NSEqualRects(_splitFocusRing.frame, frame)) {
    _splitFocusRing.frame = frame;
  }
  _splitFocusRing.hidden = NO;
}

- (void)handleFocusForTabID:(NSString *)tabID {
  if (tabID == nil || [_activeTabID isEqualToString:tabID] ||
      ![self isVisiblePaneTabID:tabID]) {
    return;
  }
  id<BrowserTabControllerDelegate> delegate = self.delegate;
  if ([delegate respondsToSelector:@selector(browserTabController:
                                                 didFocusTabWithID:)]) {
    [delegate browserTabController:self didFocusTabWithID:tabID];
  }
}

- (void)deselectActiveTab {
  _activeTabID = nil;
  _activeTabClosedAwaitingSelection = NO;
  [self updateBrowserVisibility];
}

- (BOOL)navigateTabWithID:(NSString *)tabID toURLString:(NSString *)urlString {
  if (tabID.length == 0 || urlString.length == 0) {
    return NO;
  }

  auto it = _tabRecords.find(ToStdString(tabID));
  if (it == _tabRecords.end() || it->second.isClosing) {
    return NO;
  }

  it->second.navigatedAgain = true;
  it->second.latestURL = ToStdString(urlString);
  it->second.navigationPending = true;
  [self scheduleNavigationForTabID:tabID];
  return YES;
}

- (void)navigateActiveTabToURLString:(NSString *)urlString {
  if (_activeTabID != nil) {
    [self navigateTabWithID:_activeTabID toURLString:urlString];
  }
}

- (void)scheduleNavigationForTabID:(NSString *)tabID {
  auto it = _tabRecords.find(ToStdString(tabID));
  if (it == _tabRecords.end() || it->second.isClosing ||
      it->second.creationState != BrowserTabEngineCreationStateReady ||
      !it->second.initialNavigationEnabled ||
      !RecordHasPage(it->second) || !it->second.navigationPending ||
      it->second.navigationDrainScheduled) {
    return;
  }

  it->second.navigationDrainScheduled = true;
  __weak BrowserTabController *weakSelf = self;
  NSString *drainTabID = [tabID copy];
  dispatch_async(dispatch_get_main_queue(), ^{
    [weakSelf drainNavigationForTabID:drainTabID];
  });
}

- (void)drainNavigationForTabID:(NSString *)tabID {
  auto it = _tabRecords.find(ToStdString(tabID));
  if (it == _tabRecords.end()) {
    return;
  }
  it->second.navigationDrainScheduled = false;
  if (it->second.isClosing || !it->second.navigationPending ||
      !it->second.initialNavigationEnabled ||
      it->second.creationState != BrowserTabEngineCreationStateReady ||
      !RecordHasPage(it->second)) {
    return;
  }

  const std::string target = it->second.latestURL;
  // An address the other engine shows moves the tab there, still pending.
  const BrowserPageEngine engine = [self engineForURLString:ToNSString(target)];
  if (![self record:it->second showsEngine:engine]) {
    [self switchTabWithID:tabID toEngine:engine];
    return;
  }
  if (it->second.webKitCookiesPending) {
    return;
  }
  it->second.navigationPending = false;
  it->second.hasIssuedNavigation = true;
  NSString *urlString = ToNSString(target);
  // Ladybird's page maps openarc:// to its own pages itself.
  if (ChromePageOfRecord(it->second) != nil && !IsLadybirdRecord(it->second)) {
    urlString = [BrowserChromeEngineInternalURLs loadURLStringFor:urlString];
  }
  [it->second.peerPage loadWithUrlString:urlString];
}

- (BOOL)shouldBlockNavigationFocusForTabID:(NSString *)tabID {
  auto it = _tabRecords.find(ToStdString(tabID));
  return it == _tabRecords.end() || it->second.isClosing ||
         ![_activeTabID isEqualToString:tabID];
}

- (void)visitNavigationEntriesForActiveTab:(void (^)(NSArray<NSDictionary<NSString *, NSString *> *> *,
                                                     NSInteger))completion {
  auto it = _tabRecords.find(ToStdString(_activeTabID));
  if (it == _tabRecords.end() || it->second.peerPage == nil) {
    completion(@[], 0);
    return;
  }
  completion(it->second.peerPage.navigationEntries, it->second.peerPage.currentNavigationIndex);
}

- (void)setMediaVolume:(double)volume forTabWithID:(NSString *)tabID {
  if (_mediaVolumes == nil) {
    _mediaVolumes = [NSMutableDictionary dictionary];
  }
  _mediaVolumes[tabID] = @(volume);
  auto it = _tabRecords.find(ToStdString(tabID));
  if (it != _tabRecords.end() && it->second.peerPage != nil) {
    [it->second.peerPage setMediaVolume:volume];
  }
}

/// The Chrome engine's page of a tab or a Peek ("peek-<session>"), for the forms its frames report.
- (nullable id<BrowserChromePage>)chromePageForCredentialTabID:(NSString *)tabID {
  if ([tabID hasPrefix:@"peek-"]) {
    BrowserPeekSession *session = _peekSessions[@([tabID substringFromIndex:5].intValue)];
    return session.closing ? nil : session.chromePage;
  }
  auto it = _tabRecords.find(ToStdString(tabID));
  return it == _tabRecords.end() ? nil : ChromePageOfRecord(it->second);
}

- (void)fillAddressJSON:(NSString *)json
                frameID:(NSString *)frameID
              urlPrefix:(NSString *)urlPrefix
           forTabWithID:(NSString *)tabID {
  id<BrowserChromePage> chromePage = [self chromePageForCredentialTabID:tabID];
  if ([chromePage respondsToSelector:@selector(deliverBridgeMessage:channel:frameID:urlPrefix:)]) {
    [chromePage deliverBridgeMessage:json channel:@"forms" frameID:frameID urlPrefix:urlPrefix];
  }
}

- (void)fillPasswordWithUsername:(NSString *)username
                        password:(NSString *)password
                         frameID:(NSString *)frameID
                       urlPrefix:(NSString *)urlPrefix
                    forTabWithID:(NSString *)tabID {
  auto record = _tabRecords.find(ToStdString(tabID));
  id page = record != _tabRecords.end() ? record->second.peerPage : [self chromePageForCredentialTabID:tabID];
  // The page fills only a frame still at the address asked about.
  if ([page respondsToSelector:@selector(fillPasswordInFrame:urlPrefix:username:password:)]) {
    [page fillPasswordInFrame:frameID ?: @"" urlPrefix:urlPrefix username:username password:password];
  }
}

- (void)goToHistoryOffsetInActiveTab:(NSInteger)offset {
  auto it = _tabRecords.find(ToStdString(_activeTabID));
  if (it != _tabRecords.end() && it->second.closeRequestID.empty() && it->second.peerPage != nil) {
    it->second.navigationPending = false;
    [it->second.peerPage goToHistoryOffset:offset];
  }
}

- (void)fetchText:(NSString *)urlString
    firstPartyURLString:(NSString *)firstPartyURLString
            inTabWithID:(NSString *)tabID
             completion:(void (^)(NSString *))completion {
  auto it = _tabRecords.find(ToStdString(tabID));
  if (it == _tabRecords.end() || ChromePageOfRecord(it->second) == nil) {
    completion(nil);
    return;
  }
  [self fetchChromeText:urlString
      firstPartyURLString:firstPartyURLString
              profilePath:it->second.profileCachePath ?: _profileCachePath
               completion:completion];
}

/// The Chrome engine's side of fetchText: Chrome makes no requests for the app, so the request goes out from here
/// with the profile's cookies, from which the URL loading system picks those of the address, as the page would send
/// them. `completion` gets nil for anything but a 200 answer.
- (void)fetchChromeText:(NSString *)urlString
    firstPartyURLString:(NSString *)firstPartyURLString
            profilePath:(nullable NSString *)profilePath
             completion:(void (^)(NSString *))completion {
  Class<BrowserChromeEngine> engine = BrowserChromeEngineClass();
  NSURL *url = [NSURL URLWithString:urlString];
  if (url == nil || ![(Class)engine respondsToSelector:@selector(copyCookiesOfProfilePath:ephemeral:completion:)]) {
    completion(nil);
    return;
  }
  void (^done)(NSString *) = [completion copy];
  NSURL *firstParty = [NSURL URLWithString:firstPartyURLString];
  [engine copyCookiesOfProfilePath:profilePath.length > 0 ? profilePath : nil
                         ephemeral:_usesEphemeralRequestContext
                        completion:^(NSArray<NSDictionary<NSString *, id> *> *cookies) {
                          NSURLSessionConfiguration *configuration =
                              NSURLSessionConfiguration.ephemeralSessionConfiguration;
                          configuration.requestCachePolicy = NSURLRequestReloadIgnoringLocalCacheData;
                          for (NSDictionary<NSString *, id> *cookie in cookies) {
                            NSHTTPCookie *made = ChromiumHTTPCookie(cookie);
                            if (made != nil) {
                              [configuration.HTTPCookieStorage setCookie:made];
                            }
                          }
                          NSMutableURLRequest *request = [NSMutableURLRequest requestWithURL:url];
                          request.mainDocumentURL = firstParty ?: url;
                          NSURLSession *session = [NSURLSession sessionWithConfiguration:configuration];
                          [[session dataTaskWithRequest:request
                                      completionHandler:^(NSData *data, NSURLResponse *response, NSError *error) {
                                        const NSInteger status =
                                            [response isKindOfClass:NSHTTPURLResponse.class]
                                                ? ((NSHTTPURLResponse *)response).statusCode
                                                : 0;
                                        NSString *text = error == nil && status == 200 && data != nil
                                                             ? [[NSString alloc] initWithData:data
                                                                                     encoding:NSUTF8StringEncoding]
                                                             : nil;
                                        dispatch_async(dispatch_get_main_queue(), ^{
                                          done(text);
                                        });
                                      }] resume];
                          [session finishTasksAndInvalidate];
                        }];
}

- (NSInteger)importCookies:(NSArray<NSDictionary<NSString *, id> *> *)cookies
          profileCachePath:(NSString *)profileCachePath {
  Class<BrowserChromeEngine> engine = BrowserChromeEngineClass();
  if (![(Class)engine respondsToSelector:@selector(importCookies:profilePath:ephemeral:)]) {
    return 0;
  }
  return [engine importCookies:cookies
                   profilePath:profileCachePath.length > 0 ? profileCachePath : _profileCachePath
                     ephemeral:_usesEphemeralRequestContext];
}

- (void)executeDevToolsMethod:(NSString *)method
                       params:(NSString *)paramsJSON
                  inTabWithID:(NSString *)tabID
                   completion:(void (^)(NSString *))completion {
  auto it = _tabRecords.find(ToStdString(tabID));
  if (it != _tabRecords.end() && it->second.peerPage != nil) {
    // A Chrome engine page answers every method; WebKit and Ladybird pages answer scripts and screenshots, and
    // their input arrives as AppKit events instead.
    id<BrowserPeerPage> peer = it->second.peerPage;
    void (^devTools)(NSString *, NSString *, void (^)(NSString *)) =
        ^(NSString *name, NSString *params, void (^done)(NSString *)) {
          [(id<BrowserChromePage>)peer executeDevToolsMethod:name params:params completion:done];
        };
    devTools(method, paramsJSON, ^(NSString *answer) {
      if (answer != nil || ![BrowserPeerPageInput handles:method]) {
        completion(answer);
        return;
      }
      [BrowserPeerPageInput answer:method
                            params:paramsJSON
                                 in:peer.view
                           devTools:devTools
                             reload:^(BOOL ignoringCache) {
                               [peer reloadWithIgnoringCache:ignoringCache];
                             }
                         completion:completion];
    });
    return;
  }
  completion(nil);
}

- (BOOL)fillPasswordInMainFrameWithUsername:(NSString *)username
                                   password:(NSString *)password
                                  urlPrefix:(NSString *)urlPrefix
                               forTabWithID:(NSString *)tabID {
  auto it = _tabRecords.find(ToStdString(tabID));
  if (it == _tabRecords.end() ||
      ![it->second.peerPage respondsToSelector:@selector(fillPasswordInFrame:urlPrefix:username:password:)]) {
    return NO;
  }
  [self fillPasswordWithUsername:username password:password frameID:@"" urlPrefix:urlPrefix forTabWithID:tabID];
  return YES;
}

- (void)evaluateJavaScript:(NSString *)code
              inTabWithID:(NSString *)tabID
               completion:(void (^)(NSString *))completion {
  auto it = _tabRecords.find(ToStdString(tabID));
  if (it != _tabRecords.end() && it->second.peerPage != nil) {
    [it->second.peerPage evaluate:code completion:completion];
    return;
  }
  completion(nil);
}

- (void)goBackActiveTab {
  std::string activeKey = ToStdString(_activeTabID);
  auto it = _tabRecords.find(activeKey);
  if (it == _tabRecords.end() || !it->second.closeRequestID.empty()) {
    return;
  }

  if (it->second.peerPage != nil) {
    if (PeerPageCanGoBack(it->second.peerPage)) {
      it->second.navigationPending = false;
      [it->second.peerPage goBack];
    } else {
      [self goBackAcrossEnginesForRecord:it->second tabID:_activeTabID];
    }
  }
}

- (void)goForwardActiveTab {
  std::string activeKey = ToStdString(_activeTabID);
  auto it = _tabRecords.find(activeKey);
  if (it == _tabRecords.end() || !it->second.closeRequestID.empty()) {
    return;
  }

  if (it->second.peerPage != nil && it->second.peerPage.canGoForward) {
    it->second.navigationPending = false;
    [it->second.peerPage goForward];
  }
}

- (void)reloadActiveTab {
  std::string activeKey = ToStdString(_activeTabID);
  auto it = _tabRecords.find(activeKey);
  if (it == _tabRecords.end() || !it->second.closeRequestID.empty()) {
    return;
  }

  [it->second.peerPage reloadWithIgnoringCache:NO];
}

- (void)reloadActiveTabIgnoringCache {
  std::string activeKey = ToStdString(_activeTabID);
  auto it = _tabRecords.find(activeKey);
  if (it == _tabRecords.end() || !it->second.closeRequestID.empty()) {
    return;
  }

  [it->second.peerPage reloadWithIgnoringCache:YES];
}

- (void)clearCacheAndReloadActiveTab {
  std::string activeKey = ToStdString(_activeTabID);
  auto it = _tabRecords.find(activeKey);
  if (it == _tabRecords.end() || !it->second.closeRequestID.empty()) {
    return;
  }

  id<BrowserPeerPage> page = it->second.peerPage;
  id<BrowserChromePage> chromePage = ChromePageOfRecord(it->second);
  if (![chromePage respondsToSelector:@selector(executeDevToolsMethod:params:completion:)]) {
    [page reloadWithIgnoringCache:YES];
    return;
  }
  // The profile's HTTP cache, then the page loads again from the network.
  [chromePage executeDevToolsMethod:@"Network.clearBrowserCache"
                             params:@"{}"
                         completion:^(NSString *) {
                           [page reloadWithIgnoringCache:YES];
                         }];
}

- (void)clearCookiesAndReloadActiveTab {
  std::string activeKey = ToStdString(_activeTabID);
  auto it = _tabRecords.find(activeKey);
  if (it == _tabRecords.end() || !it->second.closeRequestID.empty()) {
    return;
  }

  id<BrowserPeerPage> page = it->second.peerPage;
  id<BrowserChromePage> chromePage = ChromePageOfRecord(it->second);
  NSString *urlString = page.urlString ?: @"";
  if (![chromePage respondsToSelector:@selector(executeDevToolsMethod:params:completion:)] ||
      !([urlString hasPrefix:@"https://"] || [urlString hasPrefix:@"http://"])) {
    [page reloadWithIgnoringCache:YES];
    return;
  }
  // Only the cookies this site's page would send: the whole profile's would sign the person out everywhere.
  NSData *query = [NSJSONSerialization dataWithJSONObject:@{@"urls" : @[ urlString ]} options:0 error:nil];
  [chromePage
      executeDevToolsMethod:@"Network.getCookies"
                     params:[[NSString alloc] initWithData:query encoding:NSUTF8StringEncoding]
                 completion:^(NSString *answer) {
                   NSData *answerData = [answer dataUsingEncoding:NSUTF8StringEncoding];
                   NSDictionary *result =
                       answerData ? [NSJSONSerialization JSONObjectWithData:answerData options:0 error:nil] : nil;
                   NSArray *cookies = [result isKindOfClass:NSDictionary.class] ? result[@"cookies"] : nil;
                   if (![cookies isKindOfClass:NSArray.class]) {
                     cookies = @[];
                   }
                   dispatch_group_t group = dispatch_group_create();
                   for (NSDictionary *cookie in cookies) {
                     if (![cookie isKindOfClass:NSDictionary.class] || ![cookie[@"name"] isKindOfClass:NSString.class]) {
                       continue;
                     }
                     NSMutableDictionary *target = [NSMutableDictionary dictionaryWithObject:cookie[@"name"]
                                                                                       forKey:@"name"];
                     for (NSString *key in @[ @"domain", @"path" ]) {
                       if ([cookie[key] isKindOfClass:NSString.class]) {
                         target[key] = cookie[key];
                       }
                     }
                     NSData *body = [NSJSONSerialization dataWithJSONObject:target options:0 error:nil];
                     dispatch_group_enter(group);
                     [chromePage executeDevToolsMethod:@"Network.deleteCookies"
                                                params:[[NSString alloc] initWithData:body
                                                                             encoding:NSUTF8StringEncoding]
                                            completion:^(NSString *) {
                                              dispatch_group_leave(group);
                                            }];
                   }
                   dispatch_group_notify(group, dispatch_get_main_queue(), ^{
                     [page reloadWithIgnoringCache:NO];
                   });
                 }];
}

- (void)stopLoadingActiveTab {
  std::string activeKey = ToStdString(_activeTabID);
  auto it = _tabRecords.find(activeKey);
  if (it == _tabRecords.end()) {
    return;
  }

  if (it->second.peerPage != nil) {
    it->second.navigationPending = false;
    [it->second.peerPage stopLoading];
  }
}

- (void)saveActiveTabWithSuggestedName:(NSString *)suggestedName {
  std::string activeKey = ToStdString(_activeTabID);
  auto it = _tabRecords.find(activeKey);
  if (it == _tabRecords.end()) {
    return;
  }

  if (id<BrowserChromePage> page = ChromePageOfRecord(it->second)) {
    SaveChromePage(page, suggestedName, _hostView.window);
  }
}

- (void)captureFullPageActiveTabToPasteboard {
  std::string activeKey = ToStdString(_activeTabID);
  auto it = _tabRecords.find(activeKey);
  if (it == _tabRecords.end()) {
    return;
  }
  // The page's own DevTools session measures and captures it.
  if (id<BrowserChromePage> page = ChromePageOfRecord(it->second)) {
    [BrowserFullPageCapture
        captureWithDevTools:^(NSString *method, NSString *params, void (^done)(NSString *)) {
          [page executeDevToolsMethod:method params:params completion:done];
        }
                 completion:^(NSData *png) {
                   if (png != nil) {
                     [BrowserFullPageCapture copyPNG:png toPasteboard:NSPasteboard.generalPasteboard];
                   }
                 }];
  }
}

- (BOOL)sendActionToActivePage:(SEL)action {
  auto it = _tabRecords.find(ToStdString(_activeTabID));
  if (it != _tabRecords.end()) {
    // Chrome's view for the page is inside the page's container.
    if (id<BrowserChromePage> page = ChromePageOfRecord(it->second)) {
      return [page sendAction:action];
    }
  }
  if (it != _tabRecords.end() && it->second.peerPage != nil) {
    NSView *page = it->second.peerPage.view;
    return [page respondsToSelector:action] && [NSApp sendAction:action to:page from:nil];
  }
  return NO;
}

- (void)focusActivePage {
  auto it = _tabRecords.find(ToStdString(_activeTabID));
  if (it != _tabRecords.end() && it->second.peerPage != nil) {
    [it->second.peerPage focus];
  }
}

- (void)captureActiveTabRegionToPasteboard:(CGRect)fraction {
  std::string activeKey = ToStdString(_activeTabID);
  auto it = _tabRecords.find(activeKey);
  if (it != _tabRecords.end() && it->second.peerPage != nil) {
    [it->second.peerPage capturePictureWithFraction:fraction
                                           completion:^(NSData *png) {
                                             if (png.length == 0) return;
                                             NSPasteboard *pasteboard = NSPasteboard.generalPasteboard;
                                             [pasteboard clearContents];
                                             [pasteboard setData:png forType:NSPasteboardTypePNG];
                                           }];
  }
}

- (void)cancelDownloadWithID:(NSString *)downloadID {
  // WebKit pages' downloads, in every mode: their IDs never collide with Chrome's.
  if ([BrowserWebKitDownloads.shared cancelWithID:downloadID]) {
    return;
  }
  // Ladybird's IDs start with "ladybird-"; it may run beside Chrome after an engine switch.
  if ([downloadID hasPrefix:@"ladybird-"]) {
    [BrowserLadybirdEngineClass() cancelDownloadWithID:downloadID];
    return;
  }
  if (BrowserUsesChromium()) {
    [BrowserChromeEngineClass() cancelDownloadWithID:downloadID];
  }
}

- (void)captureTabWithID:(NSString *)tabID
                 region:(CGRect)fraction
             completion:(void (^)(NSData *))completion {
  auto it = _tabRecords.find(ToStdString(tabID));
  if (it != _tabRecords.end() && it->second.peerPage != nil) {
    [it->second.peerPage capturePictureWithFraction:fraction completion:completion];
    return;
  }
  completion(nil);
}

- (void)captureTabPreviewWithID:(NSString *)tabID
              maximumPixelWidth:(CGFloat)pixelWidth
                     completion:(void (^)(NSData *))completion {
  auto it = _tabRecords.find(ToStdString(tabID));
  if (it != _tabRecords.end() && it->second.peerPage != nil) {
    id<BrowserPeerPage> page = it->second.peerPage;
    if ([page respondsToSelector:@selector(capturePreviewWithMaximumPixelWidth:completion:)]) {
      [page capturePreviewWithMaximumPixelWidth:pixelWidth completion:completion];
    } else {
      [page capturePictureWithCompletion:completion];
    }
    return;
  }
  completion(nil);
}

- (void)captureActiveTabPictureWithCompletion:(void (^)(NSData *))completion {
  auto it = _tabRecords.find(ToStdString(_activeTabID));
  if (it != _tabRecords.end() && it->second.peerPage != nil) {
    [it->second.peerPage capturePictureWithCompletion:completion];
    return;
  }
  completion(nil);
}

- (void)pasteAndMatchStyleActiveTab {
  std::string activeKey = ToStdString(_activeTabID);
  auto it = _tabRecords.find(activeKey);
  if (it == _tabRecords.end()) {
    return;
  }
  // Chrome's page view takes pasteAndMatchStyle:, and a WebKit or Ladybird page's view pasteAsPlainText:, which
  // the responder chain only reaches while the page has the keyboard.
  if (id<BrowserChromePage> page = ChromePageOfRecord(it->second)) {
    [page sendAction:NSSelectorFromString(@"pasteAndMatchStyle:")];
    return;
  }
  if (it->second.peerPage != nil) {
    NSView *view = it->second.peerPage.view;
    if ([view respondsToSelector:@selector(pasteAsPlainText:)]) {
      [NSApp sendAction:@selector(pasteAsPlainText:) to:view from:nil];
    }
  }
}

- (void)printActiveTab {
  std::string activeKey = ToStdString(_activeTabID);
  auto it = _tabRecords.find(activeKey);
  if (it == _tabRecords.end()) {
    return;
  }

  [it->second.peerPage print];
}

- (BOOL)canCastActiveTab {
  auto it = _tabRecords.find(ToStdString(_activeTabID));
  return it != _tabRecords.end() && [ChromePageOfRecord(it->second) respondsToSelector:@selector(cast)];
}

- (void)castActiveTab {
  auto it = _tabRecords.find(ToStdString(_activeTabID));
  if (it == _tabRecords.end()) {
    return;
  }
  id<BrowserChromePage> page = ChromePageOfRecord(it->second);
  if ([page respondsToSelector:@selector(cast)]) {
    [page cast];
  }
}

- (void)setPictureInPicture:(BOOL)active forTabWithID:(NSString *)tabID {
  auto it = _tabRecords.find(ToStdString(tabID));
  if (it == _tabRecords.end() || !it->second.closeRequestID.empty()) {
    return;
  }

  // A hidden page has no surface to show, and the request would never settle, so
  // the page stays visible under the next tab until it has moved to the window.
  const std::string tabKey = ToStdString(tabID);
  it->second.keptVisibleForPictureInPicture = active;
  __weak BrowserTabController *weakSelf = self;
  __block BOOL finished = NO;
  void (^done)(void) = ^{
    if (finished) {
      return;
    }
    finished = YES;
    [weakSelf finishPictureInPictureAttemptForTabKey:tabKey];
  };
  // A Chrome engine page asks Chrome itself; its pages stay drawn when hidden.
  id<BrowserPeerPage> peer = it->second.peerPage;
  if ([peer respondsToSelector:@selector(setPictureInPicture:)]) {
    [(id<BrowserChromePage>)peer setPictureInPicture:active];
  }
  done();
}

- (void)togglePictureInPictureInActiveTab {
  auto it = _tabRecords.find(ToStdString(_activeTabID));
  if (it != _tabRecords.end() && it->second.peerPage != nil) {
    [it->second.peerPage togglePictureInPicture];
  }
}

- (void)finishPictureInPictureAttemptForTabKey:(const std::string &)tabKey {
  auto it = _tabRecords.find(tabKey);
  if (it == _tabRecords.end() || !it->second.keptVisibleForPictureInPicture) {
    return;
  }
  it->second.keptVisibleForPictureInPicture = false;
  [self updateBrowserVisibilityFocusingActiveTab:NO];
}

// Peek cards and small windows show Chrome engine pages of their own; on the other engines the page opens as a tab.
- (void)showPeekWithURLString:(NSString *)urlString {
  if (!BrowserPeekShowsEngine()) {
    [self createTabWithURLString:urlString makeActive:YES];
    return;
  }
  [self presentPeekWithURLString:urlString standalone:NO signIn:NO];
}

// Undo must never navigate a different tab's card or load an old URL in a different profile.
- (void)restorePeekWithURLString:(NSString *)urlString
                      ownerTabID:(NSString *)ownerTabID
                profileCachePath:(NSString *)profileCachePath {
  if (![_activeTabID isEqualToString:ownerTabID] || _hostView.window == nil || !BrowserPeekShowsEngine() ||
      _reportedPeekPages[ownerTabID] != nil) {
    return;
  }
  auto owner = _tabRecords.find(ToStdString(ownerTabID));
  if (owner == _tabRecords.end()) {
    return;
  }
  NSString *current = owner->second.profileCachePath ?: _profileCachePath;
  if (current == profileCachePath || [current isEqualToString:profileCachePath]) {
    [self showPeekWithURLString:urlString];
  }
}

- (void)showLittleWindowWithURLString:(NSString *)urlString {
  if (!BrowserPeekShowsEngine()) {
    [self createTabWithURLString:urlString makeActive:YES];
    return;
  }
  [self presentPeekWithURLString:urlString standalone:YES signIn:NO];
}

- (BrowserSmallWindowCompletion)prepareLittleWindowWithURLString:(NSString *)urlString
                                                  sourceSpaceID:(NSString *)sourceSpaceID
                                               profileCachePath:(NSString *)profileCachePath {
  if (!BrowserPeekShowsEngine() || _usesEphemeralRequestContext) {
    return nil;
  }
  // A deleted archive ID cannot be reused. Allocate the page first, without showing a
  // window or sending a request for the archived address until the delete succeeds.
  BrowserPeekSession *session = [[BrowserPeekSession alloc] init];
  session.sourceSpaceID = sourceSpaceID;
  session.profileCachePath = profileCachePath;
  session.preparedID = ++_nextPeekSessionID;
  BrowserPeekChromePageDelegate *delegate = [[BrowserPeekChromePageDelegate alloc] initWithController:self
                                                                                          sessionID:session.preparedID];
  session.chromeDelegate = delegate;
  session.chromePage = [BrowserChromeEngineClass() pageWithURLString:@"about:blank"
                                                         profilePath:profileCachePath
                                                           ephemeral:NO
                                                            delegate:delegate];
  if (session.chromePage == nil) {
    return nil;
  }
  return ^(BOOL present) {
    if (present) {
      [self presentPeekWithURLString:urlString standalone:YES signIn:NO restoring:session];
    } else {
      [delegate retire];
      [session.chromePage close];
    }
  };
}

- (void)showSignInWindowWithURLString:(NSString *)urlString {
  if (!BrowserPeekShowsEngine()) {
    // Ladybird shows no small window: the provider's page opens in a tab, which its callback closes.
    if (BrowserUsesLadybirdEngine()) {
      [self endSignInTabWithID:_signInTabID cancelled:YES];
      _signInTabID = [self createTabWithURLString:urlString makeActive:YES];
      return;
    }
    NSLog(@"OpenArc: web sign-in needs a Chromium engine or Ladybird; WebKit has no sign-in window yet");
    return;
  }
  [self presentPeekWithURLString:urlString standalone:YES signIn:YES];
}

- (void)showNewLittleWindow {
  if (!BrowserPeekShowsEngine()) {
    [self createTabWithURLString:@"about:blank" makeActive:YES];
    return;
  }
  [self presentPeekWithURLString:@"about:blank" standalone:YES signIn:NO];
  [_peekSessions[@(_nextPeekSessionID)].panel focusAddressField];
}

/// Closes small windows that have not been in front for the chosen time.
- (void)startSmallWindowSweep {
  if (_smallWindowSweepTimer != nil) {
    return;
  }
  __weak BrowserTabController *weakSelf = self;
  _smallWindowSweepTimer = [NSTimer scheduledTimerWithTimeInterval:60
                                                            repeats:YES
                                                              block:^(NSTimer *) {
                                                                [weakSelf sweepSmallWindows];
                                                              }];
}

- (void)sweepSmallWindows {
  const NSTimeInterval lifetime = BrowserPeekSettings.smallWindowLifetime;
  NSDate *now = NSDate.date;
  for (NSNumber *sessionID in _peekSessions.allKeys) {
    BrowserPeekSession *session = _peekSessions[sessionID];
    if (!session.standalone || session.closing || session.signIn) {
      continue;
    }
    if (session.panel.isKeyWindow) {
      session.lastUsed = now;
    } else if (lifetime > 0 && [now timeIntervalSinceDate:session.lastUsed] >= lifetime) {
      // Its page goes to the Archive, as the person's close sends it.
      NSString *urlString = session.urlString ?: @"";
      NSString *title = session.chromePage.title ?: @"";
      [self closePeekSession:sessionID.intValue];
      id<BrowserTabControllerDelegate> delegate = self.delegate;
      if ([delegate respondsToSelector:@selector(browserTabController:didCloseLittleWindowWithURLString:title:sourceSpaceID:profileCachePath:byUser:)]) {
        [delegate browserTabController:self
          didCloseLittleWindowWithURLString:urlString
                                      title:title
                              sourceSpaceID:session.sourceSpaceID
                           profileCachePath:session.profileCachePath
                                     byUser:NO];
      }
    }
  }
}

- (void)navigatePeekSession:(int)sessionID toURLString:(NSString *)urlString {
  BrowserPeekSession *session = _peekSessions[@(sessionID)];
  if (session == nil || session.closing || urlString.length == 0) {
    return;
  }
  session.urlString = urlString;
  [self reportPeekPages];
  [session.panel updateWithURLString:urlString];
  [session.chromePage loadWithUrlString:urlString];
}

- (BOOL)shouldPeekNavigationFromTabID:(NSString *)tabID toURLString:(NSString *)urlString {
  if ([_agentTabIDs containsObject:tabID]) {
    return NO;
  }
  id<BrowserTabControllerDelegate> delegate = self.delegate;
  if (_hostView.window == nil ||
      ![delegate respondsToSelector:@selector(browserTabController:shouldPeekNavigationFromTabWithID:toURLString:)]) {
    return NO;
  }
  return [delegate browserTabController:self shouldPeekNavigationFromTabWithID:tabID toURLString:urlString];
}

/// A window has one Peek card; each link from another app gets its own
/// small window.
- (void)presentPeekWithURLString:(NSString *)urlString standalone:(BOOL)standalone signIn:(BOOL)signIn {
  [self presentPeekWithURLString:urlString standalone:standalone signIn:signIn restoring:nil];
}

- (void)presentPeekWithURLString:(NSString *)urlString
                     standalone:(BOOL)standalone
                         signIn:(BOOL)signIn
                      restoring:(BrowserPeekSession *)restored {
  NSString *resolved = urlString.length > 0 ? [urlString copy] : @"about:blank";
  NSWindow *window = _hostView.window;
  if (!standalone) {
    if (window == nil) {
      [self createTabWithURLString:resolved makeActive:YES];
      return;
    }
    BrowserPeekSession *card = _peekSessions[@(_peekCardSessionID)];
    if (card != nil && !card.closing && card.chromePage != nil) {
      // Another Shift-click replaces the page in the open card.
      card.urlString = resolved;
      [card.panel updateWithURLString:resolved];
      [card.chromePage loadWithUrlString:resolved];
      return;
    }
    if (card != nil) {
      [self closePeekSession:_peekCardSessionID];
    }
  }

  if (_peekSessions == nil) {
    _peekSessions = [NSMutableDictionary dictionary];
  }
  const int sessionID = restored != nil ? restored.preparedID : ++_nextPeekSessionID;
  BrowserPeekSession *session = restored ?: [[BrowserPeekSession alloc] init];
  session.urlString = resolved;
  session.initialURLString = resolved;
  session.standalone = standalone;
  session.signIn = signIn;
  session.lastUsed = NSDate.date;
  session.ownerTabID = standalone ? nil : _activeTabID;
  if (restored == nil) {
    auto activeRecord = _tabRecords.find(ToStdString(_activeTabID));
    session.profileCachePath =
        !signIn && activeRecord != _tabRecords.end() && activeRecord->second.profileCachePath != nil
            ? activeRecord->second.profileCachePath
            : _profileCachePath;
  }
  // A small window opens in the profile its site was last moved to.
  id<BrowserTabControllerDelegate> profileDelegate = self.delegate;
  if (restored == nil && standalone && !signIn &&
      [profileDelegate respondsToSelector:@selector(browserTabController:profileCachePathForSmallWindowURLString:)]) {
    NSString *remembered = [profileDelegate browserTabController:self profileCachePathForSmallWindowURLString:resolved];
    if (remembered.length > 0) {
      session.profileCachePath = remembered;
    }
  }
  session.panel = standalone ? [BrowserPeekPanel presentStandalone] : [BrowserPeekPanel presentOverWindow:window page:_hostView];
  [session.panel updateWithURLString:resolved];
  _peekSessions[@(sessionID)] = session;
  if (!standalone) {
    _peekCardSessionID = sessionID;
    [self reportPeekPages];
  } else {
    [self startSmallWindowSweep];
  }
  __weak BrowserTabController *weakSelf = self;
  session.panel.onClose = ^{
    [weakSelf closePeekSessionByUser:sessionID];
  };
  session.panel.onNavigate = ^(NSString *target) {
    [weakSelf navigatePeekSession:sessionID toURLString:target];
  };
  session.panel.spacesProvider = ^NSArray<BrowserPeekSpace *> * {
    BrowserTabController *strongSelf = weakSelf;
    id<BrowserTabControllerDelegate> delegate = strongSelf.delegate;
    if (![delegate respondsToSelector:@selector(peekSpacesForBrowserTabController:)]) {
      return @[];
    }
    return [delegate peekSpacesForBrowserTabController:strongSelf];
  };
  if (restored == nil && standalone) {
    for (BrowserPeekSpace *space in session.panel.spacesProvider()) {
      if (space.isSelected) {
        session.sourceSpaceID = space.id;
        break;
      }
    }
  }
  [session.panel refreshOpenInTitle];
  if (standalone && !signIn &&
      [profileDelegate respondsToSelector:@selector(browserTabController:configureSmallWindow:)]) {
    [profileDelegate browserTabController:self configureSmallWindow:session.panel];
    session.panel.profileCachePath = session.profileCachePath;
    session.panel.onChangeProfile = ^(BrowserPeekProfile *profile) {
      [weakSelf movePeekSession:sessionID toProfile:profile];
    };
  }
  session.panel.onOpenInSplitView = ^{
    BrowserTabController *strongSelf = weakSelf;
    if (strongSelf == nil) {
      return;
    }
    id<BrowserTabControllerDelegate> delegate = strongSelf.delegate;
    NSString *current = strongSelf->_peekSessions[@(sessionID)].urlString;
    if (current.length == 0 || [current isEqualToString:@"about:blank"] ||
        ![delegate respondsToSelector:@selector(browserTabController:openPeekURLStringInSplitView:)]) {
      return;
    }
    [strongSelf closePeekSession:sessionID];
    [delegate browserTabController:strongSelf openPeekURLStringInSplitView:current];
  };
  session.panel.onOpenInSpace = ^(NSString *spaceID) {
    BrowserTabController *strongSelf = weakSelf;
    if (strongSelf == nil) {
      return;
    }
    id<BrowserTabControllerDelegate> delegate = strongSelf.delegate;
    NSString *current = strongSelf->_peekSessions[@(sessionID)].urlString;
    if (current.length == 0 || [current isEqualToString:@"about:blank"] ||
        ![delegate respondsToSelector:@selector(browserTabController:openPeekURLString:inSpaceWithID:)]) {
      return;
    }
    [strongSelf closePeekSession:sessionID];
    [delegate browserTabController:strongSelf openPeekURLString:current inSpaceWithID:spaceID];
  };
  session.panel.onFocusPage = ^{
    BrowserTabController *strongSelf = weakSelf;
    BrowserPeekSession *focused = strongSelf != nil ? strongSelf->_peekSessions[@(sessionID)] : nil;
    [focused.chromePage focus];
  };
  __weak BrowserPeekSession *weakSession = session;
  session.panel.onActivation = ^{
    BrowserPeekSession *shown = weakSession;
    if (!shown.closing && !shown.hiddenWithTab) {
      [shown.chromePage setPageVisible:YES];
    }
  };
  session.panel.onFind = ^(NSString *text, BOOL forward, BOOL findNext) {
    BrowserTabController *strongSelf = weakSelf;
    BrowserPeekSession *shown = strongSelf != nil ? strongSelf->_peekSessions[@(sessionID)] : nil;
    [shown.chromePage findText:text forward:forward matchCase:NO findNext:findNext];
  };
  session.panel.onSavePage = ^{
    BrowserTabController *strongSelf = weakSelf;
    BrowserPeekSession *shown = strongSelf != nil ? strongSelf->_peekSessions[@(sessionID)] : nil;
    if (shown.chromePage != nil) {
      SaveChromePage(shown.chromePage, shown.panel.title, shown.panel);
    }
  };
  session.panel.onPrint = ^{
    BrowserTabController *strongSelf = weakSelf;
    BrowserPeekSession *shown = strongSelf != nil ? strongSelf->_peekSessions[@(sessionID)] : nil;
    [shown.chromePage print];
  };
  // Back, Forward, Reload and Reload Ignoring Cache, as BrowserPeekPanel numbers them.
  session.panel.onNavigationCommand = ^(NSInteger command) {
    BrowserTabController *strongSelf = weakSelf;
    BrowserPeekSession *shown = strongSelf != nil ? strongSelf->_peekSessions[@(sessionID)] : nil;
    if (shown.chromePage != nil) {
      switch (command) {
        case 0:
          [shown.chromePage goBack];
          break;
        case 1:
          [shown.chromePage goForward];
          break;
        case 2:
        case 3:
          [shown.chromePage reloadWithIgnoringCache:command == 3];
          break;
        default:
          break;
      }
    }
  };
  session.panel.onReadZoomLevel = ^double {
    BrowserTabController *strongSelf = weakSelf;
    BrowserPeekSession *shown = strongSelf != nil ? strongSelf->_peekSessions[@(sessionID)] : nil;
    id<BrowserChromePage> page = shown.chromePage;
    return page != nil ? page.zoomLevel : NAN;
  };
  session.panel.onSetZoomLevel = ^(double level) {
    BrowserTabController *strongSelf = weakSelf;
    BrowserPeekSession *shown = strongSelf != nil ? strongSelf->_peekSessions[@(sessionID)] : nil;
    shown.chromePage.zoomLevel = level;
  };
  session.panel.onStopFinding = ^{
    BrowserTabController *strongSelf = weakSelf;
    BrowserPeekSession *shown = strongSelf != nil ? strongSelf->_peekSessions[@(sessionID)] : nil;
    [shown.chromePage stopFindingClearingSelection:YES];
  };
  // Developer Tools of a card or small window open in their own window.
  session.panel.onToggleDeveloperTools = ^{
    BrowserTabController *strongSelf = weakSelf;
    BrowserPeekSession *shown = strongSelf != nil ? strongSelf->_peekSessions[@(sessionID)] : nil;
    [shown.chromePage showDevToolsPanel:nil];
  };
  session.panel.onOpenInTab = ^{
    BrowserTabController *strongSelf = weakSelf;
    if (strongSelf == nil) {
      return;
    }
    NSString *current = strongSelf->_peekSessions[@(sessionID)].urlString;
    [strongSelf closePeekSession:sessionID];
    // An empty small window has nothing to keep.
    if (current.length > 0 && ![current isEqualToString:@"about:blank"]) {
      [strongSelf createTabWithURLString:current makeActive:YES];
    }
  };

  if (restored != nil) {
    [session.chromePage loadWithUrlString:resolved];
    [self attachPeekPageForSession:session];
  } else {
    [self startChromePeekPageForSession:session sessionID:sessionID urlString:resolved];
  }
}

/// Hides the card or window at once and closes its page without a
/// beforeunload prompt. The session, and with it the panel, goes away once the page has closed.
- (void)closePeekSession:(int)sessionID {
  BrowserPeekSession *session = _peekSessions[@(sessionID)];
  if (session == nil || session.closing) {
    return;
  }
  session.closing = YES;
  [self cancelSitePermissionsForTabID:PeekSitePermissionTabID(sessionID)];
  if (session.signIn) {
    [NSNotificationCenter.defaultCenter postNotificationName:BrowserSignInEvents.windowDidClose object:nil];
  }
  if (_peekCardSessionID == sessionID) {
    _peekCardSessionID = 0;
    [self activateShownChromePage];
  }
  [self reportPeekPages];
  // The page stays in the card until the card has closed around it.
  __weak BrowserTabController *weakSelf = self;
  [session.panel dismissWithCompletion:^{
    [weakSelf closePeekBrowserForSession:session];
  }];
}

- (void)closePeekBrowserForSession:(BrowserPeekSession *)session {
  // The page closes at once, without beforeunload; the session ends with it.
  id<BrowserChromePage> page = session.chromePage;
  session.chromePage = nil;
  [page.view removeFromSuperview];
  [page close];
  for (NSNumber *sessionID in [_peekSessions allKeysForObject:session]) {
    [self finishPeekSession:sessionID.intValue];
  }
}

/// A Chrome engine page in the card's host view.
- (void)startChromePeekPageForSession:(BrowserPeekSession *)session
                            sessionID:(int)sessionID
                            urlString:(NSString *)urlString {
  BrowserPeekChromePageDelegate *peekDelegate = [[BrowserPeekChromePageDelegate alloc] initWithController:self
                                                                                                sessionID:sessionID];
  // The engine takes the address a page is made with for its blank start, which reports no title or address of
  // its own; the card's page starts blank and then loads the link, as a tab's does.
  id<BrowserChromePage> page = [BrowserChromeEngineClass() pageWithURLString:@"about:blank"
                                                                 profilePath:session.profileCachePath
                                                                   ephemeral:_usesEphemeralRequestContext
                                                                    delegate:peekDelegate];
  if (page != nil && ![urlString isEqualToString:@"about:blank"]) {
    [page loadWithUrlString:urlString];
  }
  if (page == nil) {
    if (session.chromePage != nil) {
      return;  // A failed profile change keeps the original page.
    }
    [session.panel dismiss];
    [_peekSessions removeObjectForKey:@(sessionID)];
    if (_peekCardSessionID == sessionID) {
      _peekCardSessionID = 0;
    }
    [self createTabWithURLString:urlString makeActive:YES];
    return;
  }
  if (session.chromePage != nil) {
    [self cancelSitePermissionsForTabID:PeekSitePermissionTabID(sessionID)];
    [(BrowserPeekChromePageDelegate *)session.chromeDelegate retire];
    session.panel.title = @"";
    [session.chromePage.view removeFromSuperview];
    [session.chromePage close];
  }
  session.chromeDelegate = peekDelegate;
  session.chromePage = page;
  [self attachPeekPageForSession:session];
}

- (void)attachPeekPageForSession:(BrowserPeekSession *)session {
  id<BrowserChromePage> page = session.chromePage;
  NSView *hostView = session.panel.hostView;
  NSView *view = page.view;
  view.frame = hostView.bounds;
  view.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
  [hostView addSubview:view];
  [page setPageVisible:YES];
}

/// A small window's page reloads in another profile, since a page cannot change where it keeps its data, and its
/// site opens there from now on.
- (void)movePeekSession:(int)sessionID toProfile:(BrowserPeekProfile *)profile {
  BrowserPeekSession *session = _peekSessions[@(sessionID)];
  if (session == nil || session.closing || session.signIn || !session.standalone || profile.cachePath.length == 0 ||
      [session.profileCachePath isEqualToString:profile.cachePath]) {
    return;
  }
  NSString *urlString = session.urlString.length > 0 ? session.urlString : @"about:blank";
  id<BrowserChromePage> page = session.chromePage;
  NSString *previousPath = session.profileCachePath;
  session.profileCachePath = profile.cachePath;
  [self startChromePeekPageForSession:session sessionID:sessionID urlString:urlString];
  if (session.chromePage == nil || session.chromePage == page) {
    session.profileCachePath = previousPath;
    return;
  }
  session.panel.profileCachePath = profile.cachePath;
  id<BrowserTabControllerDelegate> delegate = self.delegate;
  if (![urlString isEqualToString:@"about:blank"] &&
      [delegate respondsToSelector:@selector(browserTabController:didMoveSmallWindowURLString:toProfileDirectory:)]) {
    [delegate browserTabController:self didMoveSmallWindowURLString:urlString toProfileDirectory:profile.directory];
  }
}

/// The engine keeps the opener's profile, but a new tab belongs to the selected Space.
/// Only attach a live panel's child when these describe the same profile.
- (BOOL)canOpenTabFromPeekPage:(id)page sessionID:(int)sessionID {
  BrowserPeekSession *session = _peekSessions[@(sessionID)];
  if (session == nil || session.closing || session.hiddenWithTab || session.chromePage != page) {
    return NO;
  }
  NSString *source = session.profileCachePath ?: _profileCachePath;
  NSString *target = self.profileCachePathForNewTabs ?: _profileCachePath;
  return source == target || [source isEqualToString:target];
}

/// Close, Escape, Command-W or a click behind: the window can reopen it.
- (void)closePeekSessionByUser:(int)sessionID {
  BrowserPeekSession *session = _peekSessions[@(sessionID)];
  if (session == nil || session.closing) {
    return;
  }
  NSString *urlString = session.urlString;
  NSString *title = session.chromePage.title ?: @"";
  const BOOL standalone = session.panel.isStandalone;
  const BOOL signIn = session.signIn;
  [self closePeekSession:sessionID];
  // A sign-in page is not a page to bring back.
  if (signIn) {
    return;
  }
  id<BrowserTabControllerDelegate> delegate = self.delegate;
  if (standalone &&
      [delegate respondsToSelector:@selector(browserTabController:didCloseLittleWindowWithURLString:title:sourceSpaceID:profileCachePath:byUser:)]) {
    [delegate browserTabController:self
        didCloseLittleWindowWithURLString:urlString
                                    title:title
                            sourceSpaceID:session.sourceSpaceID
                         profileCachePath:session.profileCachePath
                                   byUser:YES];
  }
  if (!standalone && session.ownerTabID != nil &&
      [delegate respondsToSelector:@selector(browserTabController:didClosePeekWithURLString:ownerTabID:profileCachePath:)]) {
    [delegate browserTabController:self
        didClosePeekWithURLString:urlString
                       ownerTabID:session.ownerTabID
                 profileCachePath:session.profileCachePath];
  }
}

/// Everything is going away, so nothing waits for an animation.
- (void)closeAllPeeks {
  for (NSNumber *sessionID in _peekSessions.allKeys) {
    BrowserPeekSession *session = _peekSessions[sessionID];
    if (session == nil || session.closing) {
      continue;
    }
    session.closing = YES;
    [session.panel dismiss];
    if (_peekCardSessionID == sessionID.intValue) {
      _peekCardSessionID = 0;
    }
    [self closePeekBrowserForSession:session];
  }
}

- (void)finishPeekSession:(int)sessionID {
  BrowserPeekSession *session = _peekSessions[@(sessionID)];
  if (session == nil) {
    return;
  }
  [self cancelSitePermissionsForTabID:PeekSitePermissionTabID(sessionID)];
  [session.panel dismiss];
  [_peekSessions removeObjectForKey:@(sessionID)];
  if (_peekCardSessionID == sessionID) {
    _peekCardSessionID = 0;
  }
  [self reportPeekPages];
}

- (BrowserPeekPanel *)peekPanelForSessionID:(NSInteger)sessionID {
  BrowserPeekSession *session = _peekSessions[@(sessionID)];
  return session.closing ? nil : session.panel;
}

- (BOOL)isPeekSessionStandalone:(int)sessionID {
  return _peekSessions[@(sessionID)].panel.isStandalone;
}

- (BOOL)isPeekSessionEditingAddress:(int)sessionID {
  return _peekSessions[@(sessionID)].panel.isEditingAddress;
}

- (void)handlePeekAddressChange:(NSString *)urlString session:(int)sessionID {
  BrowserPeekSession *session = _peekSessions[@(sessionID)];
  if (session == nil || session.closing || urlString.length == 0) {
    return;
  }
  session.urlString = urlString;
  [self reportPeekPages];
  [session.panel updateWithURLString:urlString];
}

// ⌥⌘I opens Developer Tools, or closes them when they are open.
- (void)showDevToolsForActiveTab {
  auto it = _tabRecords.find(ToStdString(_activeTabID));
  if (it == _tabRecords.end() || !it->second.closeRequestID.empty()) {
    return;
  }
  [self showChromeDevToolsPanel:nil ofRecord:it->second];
}

/// A Chrome engine page's Developer Tools, on `panel` (nil toggles them). They open in a window of their own,
/// docked beside the page.
- (void)showChromeDevToolsPanel:(nullable NSString *)panel ofRecord:(const TabRecord &)record {
  id<BrowserChromePage> page = ChromePageOfRecord(record);
  if (page == nil) {
    return;
  }
  BOOL closes = panel == nil && _dockedDevTools[_activeTabID] != nil;
  if (!closes) {
    [self expectDevToolsForTabID:_activeTabID];
  }
  [page showDevToolsPanel:panel];
}

- (void)inspectElementsInActiveTab {
  auto it = _tabRecords.find(ToStdString(_activeTabID));
  if (it == _tabRecords.end() || !it->second.closeRequestID.empty()) {
    return;
  }
  [self showChromeDevToolsPanel:@"inspect" ofRecord:it->second];
}

- (void)showJavaScriptConsoleForActiveTab {
  [self showDevToolsForActiveTabOnPanel:"\"console\""];
}

- (void)showNetworkInspectorForActiveTab {
  [self showDevToolsForActiveTabOnPanel:"\"network\""];
}

- (void)showDevToolsForActiveTabOnPanel:(const char*)panel {
  auto it = _tabRecords.find(ToStdString(_activeTabID));
  if (it == _tabRecords.end() || !it->second.closeRequestID.empty()) {
    return;
  }
  // `panel` is a JSON string, as Developer Tools' preference holds it: "\"console\"".
  NSString *name = [@(panel) stringByTrimmingCharactersInSet:[NSCharacterSet characterSetWithCharactersInString:@"\""]];
  [self showChromeDevToolsPanel:name ofRecord:it->second];
}

- (NSArray<NSData *> *)activeTabCertificateChain {
  auto it = _tabRecords.find(ToStdString(_activeTabID));
  if (it != _tabRecords.end() && it->second.peerPage != nil) {
    return it->second.peerPage.certificateChain;
  }
  return @[];
}

- (void)requestActiveTabWebAppManifestWithScript:(NSString *)script
                                      completion:(void (^)(NSString *payloadJSON))completion {
  std::string activeKey = ToStdString(_activeTabID);
  auto it = _tabRecords.find(activeKey);
  if (it != _tabRecords.end() && it->second.peerPage != nil) {
    // The script runs through the page's DevTools methods, awaiting the manifest.
    NSDictionary *params = @{@"expression" : script ?: @"", @"awaitPromise" : @YES, @"returnByValue" : @YES};
    NSData *paramsData = [NSJSONSerialization dataWithJSONObject:params options:0 error:nil];
    NSString *paramsJSON = [[NSString alloc] initWithData:paramsData encoding:NSUTF8StringEncoding];
    [self executeDevToolsMethod:@"Runtime.evaluate"
                         params:paramsJSON
                    inTabWithID:_activeTabID
                     completion:^(NSString *answer) {
                       NSData *answerData = [answer dataUsingEncoding:NSUTF8StringEncoding];
                       NSDictionary *reply =
                           answerData ? [NSJSONSerialization JSONObjectWithData:answerData options:0 error:nil] : nil;
                       NSDictionary *result =
                           [reply isKindOfClass:NSDictionary.class] ? reply[@"result"] : nil;
                       id value = [result isKindOfClass:NSDictionary.class] ? result[@"value"] : nil;
                       completion([value isKindOfClass:NSString.class] ? value : nil);
                     }];
    return;
  }
  completion(nil);
}

- (void)requestActiveTabSelectedTextWithCompletion:(void (^)(NSString *))completion {
  auto it = _tabRecords.find(ToStdString(_activeTabID));
  if (it != _tabRecords.end() && it->second.peerPage != nil) {
    [it->second.peerPage selectedTextWithCompletion:completion];
    return;
  }
  completion(nil);
}

- (void)reportMedia:(const MediaFrameState &)state forTabID:(NSString *)tabID record:(TabRecord &)record {
  if (state == record.reportedMedia) {
    return;
  }
  record.reportedMedia = state;
  id<BrowserTabControllerDelegate> delegate = self.delegate;
  SEL selector = @selector(browserTabController:
                     didChangeMediaStateForTabWithID:audible:playing:paused:video:hasPreviousTrack:hasNextTrack:pictureInPicture:canToggleMicrophone:canToggleCamera:microphoneActive:cameraActive:title:);
  if ([delegate respondsToSelector:selector]) {
    [delegate browserTabController:self
        didChangeMediaStateForTabWithID:tabID
                                audible:state.audible
                                playing:state.playing
                                 paused:state.paused
                                  video:state.video
                       hasPreviousTrack:state.hasPreviousTrack
                           hasNextTrack:state.hasNextTrack
                       pictureInPicture:state.pictureInPicture
                    canToggleMicrophone:state.canToggleMicrophone
                        canToggleCamera:state.canToggleCamera
                       microphoneActive:state.microphoneActive
                           cameraActive:state.cameraActive
                                  title:ToNSString(state.title)];
  }
}

- (void)handleRenderProcessTerminatedForTabID:(NSString *)tabID errorCode:(int)errorCode {
  [self forgetPageFullscreenForTabID:tabID];
  auto record = _tabRecords.find(ToStdString(tabID));
  if (record != _tabRecords.end()) {
    [self stopFairPlayForRecord:record->second];
  }
  id<BrowserTabControllerDelegate> delegate = self.delegate;
  if ([delegate respondsToSelector:@selector(browserTabController:renderProcessTerminatedForTabWithID:errorCode:)]) {
    [delegate browserTabController:self renderProcessTerminatedForTabWithID:tabID errorCode:errorCode];
  }
}

- (void)controlMediaInTabWithID:(NSString *)tabID action:(NSString *)action {
  auto it = _tabRecords.find(ToStdString(tabID));
  if (it != _tabRecords.end() && it->second.peerPage != nil) {
    [it->second.peerPage controlMedia:action];
  }
}

- (void)setAudioMuted:(BOOL)muted forTabWithID:(NSString *)tabID {
  auto it = _tabRecords.find(ToStdString(tabID));
  if (it == _tabRecords.end()) {
    return;
  }

  it->second.audioMuted = muted;
  it->second.fairPlayBridge.tabMuted = muted;
  it->second.protectedVideo.tabMuted = muted;
  [it->second.peerPage setAudioMuted:muted];
}

- (void)requestSitePermissionForTabID:(NSString *)tabID
                               origin:(NSString *)origin
                                kinds:(NSArray<NSString *> *)kinds
                              pending:(PendingSitePermission)pending {
  const int requestID = ++_nextSitePermissionID;
  pending.tabID = ToStdString(tabID);
  _sitePermissions[requestID] = pending;
  id<BrowserTabControllerDelegate> delegate = self.delegate;
  SEL selector = @selector(browserTabController:didRequestSitePermission:forTabWithID:origin:kinds:mediaAccess:);
  if (![delegate respondsToSelector:selector]) {
    [self resolveSitePermissionRequest:requestID allowed:nil];
    return;
  }
  [delegate browserTabController:self
        didRequestSitePermission:requestID
                    forTabWithID:tabID
                          origin:origin
                           kinds:kinds
                     mediaAccess:NO];
}

- (void)resolveSitePermissionRequest:(NSInteger)requestID allowed:(NSNumber *)allowed {
  auto it = _sitePermissions.find(static_cast<int>(requestID));
  if (it == _sitePermissions.end()) {
    return;
  }
  PendingSitePermission pending = it->second;
  _sitePermissions.erase(it);
  if (pending.chromeDecision != nil) {
    pending.chromeDecision(allowed);
  }
}

/// The Chrome engine page on screen, whose profile keeps the site settings, when it can read them.
- (nullable id<BrowserChromePage>)siteSettingsChromePage {
  auto it = _tabRecords.find(ToStdString(_activeTabID));
  id<BrowserChromePage> page = it == _tabRecords.end() ? nil : ChromePageOfRecord(it->second);
  return [page respondsToSelector:@selector(contentSettingForURLString:kind:)] ? page : nil;
}

- (NSDictionary<NSString *, NSString *> *)siteSettingsForURLString:(NSString *)urlString {
  id<BrowserChromePage> chromePage = [self siteSettingsChromePage];
  if (urlString.length == 0 || chromePage == nil) {
    return @{};
  }
  NSMutableDictionary<NSString *, NSString *> *settings = [NSMutableDictionary dictionary];
  for (NSString *kind in SiteSettingKinds()) {
    const NSInteger value = [chromePage contentSettingForURLString:urlString kind:kind];
    const NSInteger fallback = [chromePage contentSettingForURLString:@"" kind:kind];
    NSString *name = SiteSettingValueName(value);
    if (value != fallback && name != nil) {
      settings[kind] = name;
    }
  }
  return settings;
}

- (void)setSiteSetting:(NSString *)kind value:(NSString *)value forURLString:(NSString *)urlString {
  id<BrowserChromePage> chromePage = [self siteSettingsChromePage];
  if (urlString.length == 0 || chromePage == nil || ![SiteSettingKinds() containsObject:kind]) {
    return;
  }
  // The profile default's own value is stored as the default, so the site
  // follows later changes to it instead of keeping a hidden copy.
  NSInteger setting = SiteSettingValue(value);
  if (setting == [chromePage contentSettingForURLString:@"" kind:kind]) {
    setting = kContentSettingDefault;
  }
  [chromePage setContentSetting:setting forURLString:urlString kind:kind];
}

- (void)dismissSitePermissionPromptWithID:(uint64_t)promptID {
  for (auto it = _sitePermissions.begin(); it != _sitePermissions.end(); ++it) {
    if (it->second.chromeDecision != nil && it->second.promptID == promptID) {
      const NSInteger requestID = it->first;
      _sitePermissions.erase(it);
      [self notifySitePermissionDismissed:requestID];
      return;
    }
  }
}

/// A closing page withdraws its requests. Chromium withdraws its own prompts when a page navigates.
- (void)cancelSitePermissionsForTabID:(NSString *)tabID {
  const std::string tabKey = ToStdString(tabID);
  std::vector<int> requestIDs;
  for (const auto &entry : _sitePermissions) {
    if (entry.second.tabID == tabKey) {
      requestIDs.push_back(entry.first);
    }
  }
  for (int requestID : requestIDs) {
    [self resolveSitePermissionRequest:requestID allowed:nil];
    [self notifySitePermissionDismissed:requestID];
  }
}

- (void)notifySitePermissionDismissed:(NSInteger)requestID {
  id<BrowserTabControllerDelegate> delegate = self.delegate;
  if ([delegate respondsToSelector:@selector(browserTabController:didDismissSitePermissionRequest:)]) {
    [delegate browserTabController:self didDismissSitePermissionRequest:requestID];
  }
}

- (double)zoomLevelForTabWithID:(NSString *)tabID {
  auto it = _tabRecords.find(ToStdString(tabID));
  if (it != _tabRecords.end() && it->second.peerPage != nil) {
    return it->second.peerPage.zoomLevel;
  }
  return NAN;
}

- (void)setActiveTabZoomLevel:(double)zoomLevel {
  std::string activeKey = ToStdString(_activeTabID);
  auto it = _tabRecords.find(activeKey);
  if (it == _tabRecords.end()) {
    return;
  }

  it->second.peerPage.zoomLevel = zoomLevel;
}

- (void)findInActiveTabWithText:(NSString *)text
                         forward:(BOOL)forward
                       matchCase:(BOOL)matchCase
                        findNext:(BOOL)findNext {
  std::string activeKey = ToStdString(_activeTabID);
  auto it = _tabRecords.find(activeKey);
  if (it == _tabRecords.end()) {
    return;
  }

  [it->second.peerPage find:text forward:forward matchCase:matchCase];
}

- (void)stopFindingInActiveTabWithClearSelection:(BOOL)clearSelection {
  std::string activeKey = ToStdString(_activeTabID);
  auto it = _tabRecords.find(activeKey);
  if (it == _tabRecords.end()) {
    return;
  }

  if (clearSelection) {
    [it->second.peerPage stopFinding];
  }
}

- (BOOL)requestCloseTabWithID:(NSString *)tabID requestID:(NSString *)requestID {
  auto it = _tabRecords.find(ToStdString(tabID));
  if (requestID.length == 0 || it == _tabRecords.end() ||
      it->second.isClosing || !it->second.closeRequestID.empty()) {
    return NO;
  }

  it->second.closeRequestID = ToStdString(requestID);
  // The next tab shows first, under this page, as a switch does; the page closes once that tab has drawn. A page
  // whose unload handlers run may still ask before closing, so it does this only once the close goes through.
  const BOOL showsSuccessor = !ChromePageRunsUnloadHandlers(it->second) &&
                              [self showSuccessorBeforeClosingTabWithID:tabID];
  it = _tabRecords.find(ToStdString(tabID));
  if (it == _tabRecords.end()) return YES;
  it->second.isClosing = true;
  __weak BrowserTabController *weakSelf = self;
  NSString *closingTabID = [tabID copy];
  NSString *closingRequestID = [requestID copy];
  dispatch_block_t close = ^{
    BrowserTabController *controller = weakSelf;
    if (controller != nil) {
      [controller closeRequestedTabWithID:closingTabID requestID:closingRequestID];
    }
  };
  if (showsSuccessor) {
    [self runAfterPageCoverOfTabID:tabID block:close];
  } else {
    close();
  }
  return YES;
}

- (void)closeRequestedTabWithID:(NSString *)tabID requestID:(NSString *)requestID {
  auto it = _tabRecords.find(ToStdString(tabID));
  if (it == _tabRecords.end() || it->second.closeRequestID != ToStdString(requestID)) {
    return;
  }
  // Retain the latest pending navigation. Cancel must not drop an address
  // accepted before this close, including the initial deferred engine load.
  // The Chrome engine page goes once its handlers ran (webKitPageDidRequestClose:), or stays
  // (chromePageDidCancelClose:).
  if (CloseChromePageRunningUnloadHandlers(it->second)) {
    return;
  }
  [_successorsShownBeforeClose removeObjectForKey:tabID];
  const BOOL wasActive = [_activeTabID isEqualToString:tabID];
  [self retirePageForTabID:tabID record:it->second];
  it = _tabRecords.find(ToStdString(tabID));
  if (it == _tabRecords.end()) return;
  _tabRecords.erase(it);
  if (wasActive) {
    [self showSuccessorOfClosedActiveTabWithID:tabID];
  }
  [self notifyCloseRequestForTabID:tabID requestID:requestID
                          outcome:BrowserTabCloseRequestOutcomeClosed];
  [self.delegate browserTabController:self didCloseTabWithID:tabID];
  [self updateBrowserVisibilityFocusingActiveTab:wasActive];
}

// Shows the tab the model will select after `tabID` closes while `tabID`'s page stays on top as the cover, as a
// switch does. YES when the page covers it now and the close should wait for it to draw.
- (BOOL)showSuccessorBeforeClosingTabWithID:(NSString *)tabID {
  if (![_activeTabID isEqualToString:tabID] || _visibleLayoutTabIDs != nil) {
    return NO;
  }
  id<BrowserTabControllerDelegate> delegate = self.delegate;
  if (![delegate respondsToSelector:@selector(browserTabController:tabIDToShowAfterClosingTabWithID:)]) {
    return NO;
  }
  NSString *next = [delegate browserTabController:self tabIDToShowAfterClosingTabWithID:tabID];
  auto nextRecord = next.length > 0 ? _tabRecords.find(ToStdString(next)) : _tabRecords.end();
  if (nextRecord == _tabRecords.end() || nextRecord->second.isClosing || [next isEqualToString:tabID]) {
    return NO;
  }
  if (_successorsShownBeforeClose == nil) {
    _successorsShownBeforeClose = [NSMutableDictionary dictionary];
  }
  _successorsShownBeforeClose[tabID] = next;
  _activeTabID = [next copy];
  _activeTabClosedAwaitingSelection = NO;
  // A closing page is never a cover, since its view may go any moment; this one stays until the cover is done.
  auto closing = _tabRecords.find(ToStdString(tabID));
  const bool wasClosing = closing != _tabRecords.end() && closing->second.isClosing;
  if (wasClosing) closing->second.isClosing = false;
  [self updateBrowserVisibility];
  closing = _tabRecords.find(ToStdString(tabID));
  if (wasClosing && closing != _tabRecords.end()) closing->second.isClosing = true;
  return YES;
}

// Runs `block` once `tabID`'s page no longer covers the page shown in its place: that page drew, or the cover gave
// up. Right away when it covers nothing.
- (void)runAfterPageCoverOfTabID:(NSString *)tabID block:(dispatch_block_t)block {
  if (_pageCoverKey != ToStdString(tabID)) {
    block();
    return;
  }
  if (_afterPageCoverBlocks == nil) {
    _afterPageCoverBlocks = [NSMutableArray array];
  }
  [_afterPageCoverBlocks addObject:[block copy]];
  // The cover waits 0.25 s for a frame and two more to fade; a cover replaced by another switch never finishes.
  __weak BrowserTabController *weakSelf = self;
  dispatch_after(dispatch_time(DISPATCH_TIME_NOW, (int64_t)(0.6 * NSEC_PER_SEC)), dispatch_get_main_queue(), ^{
    [weakSelf runAfterPageCoverBlocks];
  });
}

- (void)runAfterPageCoverBlocks {
  NSArray<dispatch_block_t> *blocks = _afterPageCoverBlocks;
  _afterPageCoverBlocks = nil;
  for (dispatch_block_t block in blocks) {
    block();
  }
}

- (void)notifyCloseRequestForTabID:(NSString *)tabID
                       requestID:(NSString *)requestID
                         outcome:(BrowserTabCloseRequestOutcome)outcome {
  id<BrowserTabControllerDelegate> delegate = self.delegate;
  if (requestID.length > 0 &&
      [delegate respondsToSelector:@selector(browserTabController:didFinishCloseRequestForTabWithID:requestID:outcome:)]) {
    [delegate browserTabController:self didFinishCloseRequestForTabWithID:tabID
                         requestID:requestID outcome:outcome];
  }
}

/// A tab's window, or a Peek's own panel for its `peek-N` id.
- (NSWindow *)dialogWindowForTabID:(NSString *)tabID {
  if ([tabID hasPrefix:@"peek-"]) {
    BrowserPeekSession *session = _peekSessions[@([tabID substringFromIndex:5].intValue)];
    return session.closing ? nil : session.panel;
  }
  return _hostView.window;
}

- (void)setWarmTabIDs:(NSArray<NSString *> *)tabIDs {
  NSSet<NSString *> *next = [NSSet setWithArray:tabIDs];
  if ([_warmTabIDs isEqualToSet:next]) {
    return;
  }
  _warmTabIDs = next;
  [self updateBrowserVisibilityFocusingActiveTab:NO];
}

- (void)trackAgentPageForTabID:(NSString *)tabID {
  auto it = _tabRecords.find(ToStdString(tabID));
  if (it == _tabRecords.end() || !it->second.peerPage ||
      EngineOfRecordPage(it->second) != BrowserEngineChrome || !BrowserUsesChromium()) {
    return;
  }
  id<BrowserChromePage> page = ChromePageOfRecord(it->second);
  [AgentChromeTargets() setObject:@"" forKey:page];
  __weak id<BrowserChromePage> weakPage = page;
  ReadTargetInfo(page, ^(NSDictionary *info) {
    id<BrowserChromePage> current = weakPage;
    NSString *target = info[@"targetId"];
    if (current && target.length && [AgentChromeTargets() objectForKey:current]) {
      [AgentChromeTargets() setObject:target forKey:current];
    }
  });
}

- (void)setAgentTabIDs:(NSArray<NSString *> *)tabIDs {
  NSSet<NSString *> *next = [NSSet setWithArray:tabIDs];
  if ([_agentTabIDs isEqualToSet:next]) {
    return;
  }
  for (NSString *tabID in _agentTabIDs) {
    if (![next containsObject:tabID]) {
      auto it = _tabRecords.find(ToStdString(tabID));
      if (it != _tabRecords.end() && it->second.peerPage) {
        [AgentChromeTargets() removeObjectForKey:(id<BrowserChromePage>)it->second.peerPage];
      }
    }
  }
  for (NSString *tabID in next) {
    if (![_agentTabIDs containsObject:tabID]) {
      [self trackAgentPageForTabID:tabID];
    }
  }
  _agentTabIDs = next;
  [self updateBrowserVisibilityFocusingActiveTab:NO];
}

- (NSInteger)translateTabWithID:(NSString *)tabID toLanguage:(NSString *)language {
  auto it = _tabRecords.find(ToStdString(tabID));
  if (it == _tabRecords.end()) {
    return 0;
  }
  id<BrowserChromePage> chromePage = ChromePageOfRecord(it->second);
  if ([chromePage respondsToSelector:@selector(translateToLanguage:)]) {
    return [chromePage translateToLanguage:language];
  }
  return 0;
}

- (void)revertTranslationForTabWithID:(NSString *)tabID {
  auto it = _tabRecords.find(ToStdString(tabID));
  id<BrowserChromePage> chromePage = it != _tabRecords.end() ? ChromePageOfRecord(it->second) : nil;
  if ([chromePage respondsToSelector:@selector(revertTranslation)]) {
    [chromePage revertTranslation];
  }
}

- (NSInteger)translationStateForTabWithID:(NSString *)tabID {
  auto it = _tabRecords.find(ToStdString(tabID));
  if (it == _tabRecords.end()) {
    return 0;
  }
  id<BrowserChromePage> chromePage = ChromePageOfRecord(it->second);
  if ([chromePage respondsToSelector:@selector(translationState)]) {
    return chromePage.translationState;
  }
  return 0;
}

- (NSDictionary<NSString *, NSNumber *> *)rendererProcessIDsByTabID {
  NSMutableDictionary<NSString *, NSNumber *> *result = [NSMutableDictionary dictionary];
  for (const auto &entry : _tabRecords) {
    if (id<BrowserChromePage> page = ChromePageOfRecord(entry.second)) {
      if (page.rendererProcessID > 0) {
        result[ToNSString(entry.first)] = @(page.rendererProcessID);
      }
    }
  }
  return result;
}

- (void)cancelDialogsForTabID:(NSString *)tabID {
  [_screenSharePickers[tabID] cancel];
}

- (void)invalidateCloseRequestForTabID:(NSString *)tabID {
  auto it = _tabRecords.find(ToStdString(tabID));
  if (it == _tabRecords.end()) return;
  // Structural/forced closure supersedes the manual request. Late replies
  // carry its old nonce and cannot create a manual-close outcome.
  it->second.closeRequestID.clear();
}

- (void)closeTabWithID:(NSString *)tabID {
  [self closeTabWithID:tabID forceClose:NO];
}

- (void)closeTabWithID:(NSString *)tabID forceClose:(BOOL)forceClose {
  std::string tabKey = ToStdString(tabID);
  auto it = _tabRecords.find(tabKey);
  if (it == _tabRecords.end()) {
    return;
  }

  it->second.isClosing = true;
  it->second.navigationPending = false;
  [self invalidateCloseRequestForTabID:tabID];
  if (!forceClose && CloseChromePageRunningUnloadHandlers(it->second)) {
    return;
  }
  const BOOL wasActive = [_activeTabID isEqualToString:tabID];
  if (it->second.peerPage != nil) {
    [self retirePageForTabID:tabID record:it->second];
  }
  _tabRecords.erase(tabKey);
  [self endSignInTabWithID:tabID cancelled:YES];
  if (wasActive) {
    [self showSuccessorOfClosedActiveTabWithID:tabID];
  }
  [self.delegate browserTabController:self didCloseTabWithID:tabID];
  [self updateBrowserVisibilityFocusingActiveTab:wasActive];
}

- (BrowserTabPageTransfer *)detachTabWithID:(NSString *)tabID {
  std::string tabKey = ToStdString(tabID);
  auto it = _tabRecords.find(tabKey);
  if (it == _tabRecords.end()) return nil;
  TabRecord &record = it->second;
  if (record.peerPage == nil || record.creationState != BrowserTabEngineCreationStateReady || record.isClosing ||
      !record.closeRequestID.empty() || _screenSharePickers[tabID] != nil) {
    return nil;
  }
  return [self detachPeerTabWithID:tabID record:record];
}

- (BrowserTabPageTransfer *)detachPeerTabWithID:(NSString *)tabID record:(TabRecord &)record {
  [self closePeekSessionsOwnedByTabID:tabID];
  const MediaFrameState media = record.reportedMedia;
  [self reportMedia:MediaFrameState() forTabID:tabID record:record];
  record.reportedMedia = media;
  [(id)record.peerPage setDelegate:nil];
  BrowserTabPageTransfer *transfer = [[BrowserTabPageTransfer alloc] initWithRecord:record
                                                                       mediaVolume:_mediaVolumes[tabID]];
  [_mediaVolumes removeObjectForKey:tabID];
  NSView *view = record.peerPage.view;
  _tabRecords.erase(ToStdString(tabID));
  [view removeFromSuperview];
  if ([_activeTabID isEqualToString:tabID]) {
    _activeTabID = nil;
  }
  if ([_visibleLayoutTabIDs containsObject:tabID]) {
    NSMutableArray<NSString *> *remaining = [_visibleLayoutTabIDs mutableCopy];
    [remaining removeObject:tabID];
    _visibleLayoutTabIDs = remaining.count > 1 ? remaining : nil;
    _visibleLayoutFractions = nil;
  }
  [self updateBrowserVisibilityFocusingActiveTab:NO];
  return transfer;
}

- (NSString *)adoptTabPage:(BrowserTabPageTransfer *)transfer makeActive:(BOOL)makeActive {
  NSString *tabID = NSUUID.UUID.UUIDString;
  TabRecord record = transfer->_record;
  transfer->_adopted = YES;
  // Cookies still coming over would wake the old window's record.
  record.webKitCookiesPending = false;
  id<BrowserPeerPage> page = record.peerPage;
  [(id)page setDelegate:self];
  const MediaFrameState media = record.reportedMedia;
  record.reportedMedia = MediaFrameState();
  _tabRecords[ToStdString(tabID)] = record;
  if (transfer->_mediaVolume != nil) {
    if (_mediaVolumes == nil) _mediaVolumes = [NSMutableDictionary dictionary];
    _mediaVolumes[tabID] = transfer->_mediaVolume;
  }
  if (makeActive || _activeTabID == nil) {
    _activeTabID = [tabID copy];
  }
  BrowserTabHostView *hostView = _hostView;
  if (hostView != nil) {
    page.view.hidden = YES;
    [hostView addSubview:page.view positioned:NSWindowBelow relativeTo:nil];
    SyncPageViewFrame(hostView, page.view);
  }
  [self updateBrowserVisibilityFocusingActiveTab:[_activeTabID isEqualToString:tabID]];
  __weak BrowserTabController *weakSelf = self;
  dispatch_async(dispatch_get_main_queue(), ^{
    BrowserTabController *controller = weakSelf;
    if (controller == nil) return;
    auto it = controller->_tabRecords.find(ToStdString(tabID));
    if (it == controller->_tabRecords.end() || it->second.peerPage != page) return;
    [controller reportMedia:media forTabID:tabID record:it->second];
    NSString *favicon = ToNSString(it->second.faviconURL);
    [controller.delegate browserTabController:controller
                           didUpdateTabWithID:tabID
                                        title:page.title.length > 0 ? page.title : nil
                                    urlString:page.urlString.length > 0 ? page.urlString : nil
                             faviconURLString:favicon.length > 0 ? favicon : nil];
    [controller reportNavigationStateForTabID:tabID];
  });
  return tabID;
}

/// Save Video Frame As… and Copy Video Frame: a picture of the player as shown,
/// with its controls hidden for the moment. A frame of another site's video cannot
/// be read through a canvas, so the page's own pixels are taken.
- (void)captureVideoFrameForTabID:(NSString *)tabID sourceURL:(NSString *)sourceURL save:(BOOL)save {
  auto it = _tabRecords.find(ToStdString(tabID));
  if (it == _tabRecords.end() || it->second.peerPage == nil) return;
  id<BrowserPeerPage> page = it->second.peerPage;
  NSData *json = [NSJSONSerialization dataWithJSONObject:@[ sourceURL ] options:0 error:nil];
  NSString *source = [[NSString alloc] initWithData:json encoding:NSUTF8StringEncoding];
  NSString *find = [NSString stringWithFormat:
      @"[...document.querySelectorAll('video')].find(m => m.currentSrc === %@[0] || m.src === %@[0])",
      source, source];
  NSString *script = [NSString stringWithFormat:
      @"(() => { const v = %@; if (!v) return ''; window.__openArcFrameControls = v.controls; v.controls = false;"
       " const r = v.getBoundingClientRect(), w = visualViewport.width, h = visualViewport.height;"
       " return JSON.stringify([r.left / w, r.top / h, r.width / w, r.height / h]); })()",
      find];
  NSString *restore = [NSString stringWithFormat:
      @"(() => { const v = %@; if (v && '__openArcFrameControls' in window) v.controls = window.__openArcFrameControls; })();",
      find];
  __weak BrowserTabController *weakSelf = self;
  [self evaluateJavaScript:script
               inTabWithID:tabID
                completion:^(NSString *result) {
                  NSArray<NSNumber *> *rect = result.length > 0
                      ? [NSJSONSerialization JSONObjectWithData:[result dataUsingEncoding:NSUTF8StringEncoding]
                                                        options:0
                                                          error:nil]
                      : nil;
                  if (![rect isKindOfClass:NSArray.class] || rect.count != 4) return;
                  const CGRect fraction = CGRectMake(rect[0].doubleValue, rect[1].doubleValue,
                                                     rect[2].doubleValue, rect[3].doubleValue);
                  // One frame for the controls to go before the picture.
                  dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 100 * NSEC_PER_MSEC), dispatch_get_main_queue(), ^{
                    [page capturePictureWithFraction:fraction completion:^(NSData *png) {
                      [page evaluate:restore
                          completion:^(NSString *) {
                          }];
                      if (png == nil) return;
                      if (!save) {
                        [NSPasteboard.generalPasteboard clearContents];
                        [NSPasteboard.generalPasteboard setData:png forType:NSPasteboardTypePNG];
                        return;
                      }
                      NSWindow *window = weakSelf.hostWindowForSheets;
                      NSSavePanel *panel = [NSSavePanel savePanel];
                      panel.allowedContentTypes = @[ UTTypePNG ];
                      panel.nameFieldStringValue = NSLocalizedString(@"browser.context.video_frame_file_name", nil);
                      void (^write)(NSModalResponse) = ^(NSModalResponse response) {
                        if (response == NSModalResponseOK && panel.URL != nil) [png writeToURL:panel.URL atomically:YES];
                      };
                      if (window != nil) {
                        [panel beginSheetModalForWindow:window completionHandler:write];
                      } else {
                        write([panel runModal]);
                      }
                    }];
                  });
                }];
}

- (NSWindow *)hostWindowForSheets {
  return _hostView.window;
}

- (void)handlePageFullscreen:(BOOL)fullscreen forTabID:(NSString *)tabID {
  if (_tabRecords.find(ToStdString(tabID)) == _tabRecords.end()) return;
  if (fullscreen) {
    if (_pageFullscreenTabID != nil && ![_pageFullscreenTabID isEqualToString:tabID]) {
      [self notifyPageFullscreen:NO forTabID:_pageFullscreenTabID];
    }
    _pageFullscreenTabID = [tabID copy];
  } else if ([_pageFullscreenTabID isEqualToString:tabID]) {
    _pageFullscreenTabID = nil;
  } else {
    return;
  }
  [self updateBrowserVisibilityFocusingActiveTab:NO];
  [self notifyPageFullscreen:fullscreen forTabID:tabID];
}

- (void)notifyPageFullscreen:(BOOL)fullscreen forTabID:(NSString *)tabID {
  id<BrowserTabControllerDelegate> delegate = self.delegate;
  if ([delegate respondsToSelector:@selector(browserTabController:didChangePageFullscreenForTabWithID:fullscreen:)]) {
    [delegate browserTabController:self didChangePageFullscreenForTabWithID:tabID fullscreen:fullscreen];
  }
}

/// A page that leaves this window, closes or loses its renderer is out of fullscreen.
- (void)forgetPageFullscreenForTabID:(NSString *)tabID {
  if (![_pageFullscreenTabID isEqualToString:tabID]) return;
  _pageFullscreenTabID = nil;
  [self notifyPageFullscreen:NO forTabID:tabID];
}

- (void)exitPageFullscreen {
  for (auto &entry : _tabRecords) {
    if (entry.second.peerPage.isFullscreen) {
      [entry.second.peerPage exitFullscreen];
    }
  }
}

- (void)closeAllTabs {
  std::vector<std::string> tabIDs;
  tabIDs.reserve(_tabRecords.size());
  for (const auto &entry : _tabRecords) {
    tabIDs.push_back(entry.first);
  }

  for (const auto &tabID : tabIDs) {
    [self closeTabWithID:ToNSString(tabID)];
  }
}

- (void)prepareForEngineShutdown {
  self.delegate = nil;
  if (_activeEngineObserver != nil) {
    [NSNotificationCenter.defaultCenter removeObserver:_activeEngineObserver];
    _activeEngineObserver = nil;
  }
  if (_enginePolicyObserver != nil) {
    [NSNotificationCenter.defaultCenter removeObserver:_enginePolicyObserver];
    _enginePolicyObserver = nil;
  }
  if (_focusRingPreferenceObserver != nil) {
    [NSNotificationCenter.defaultCenter removeObserver:_focusRingPreferenceObserver];
    _focusRingPreferenceObserver = nil;
  }
  [_splitFocusRing removeFromSuperview];
  _splitFocusRing = nil;
  [self closeAllPeeks];
  for (BrowserSplitDividerView *divider in _splitDividers) {
    [divider removeFromSuperview];
  }
  _splitDividers = nil;
  for (NSString *tabID in _dockedDevTools.allKeys) {
    for (id observer in _dockedDevToolsObservers[tabID]) {
      [NSNotificationCenter.defaultCenter removeObserver:observer];
    }
  }
  _dockedDevTools = nil;
  _dockedDevToolsObservers = nil;
  _pendingDevToolsTabID = nil;
  [_pageFrameWatcher cancel];
  [self stopFadingPageCover];
  _pageCoverKey.clear();
  _pageCoverIncomingKey.clear();
  _shownPageKey.clear();
  _hostView.controller = nil;
  _hostView = nil;
  _activeTabID = nil;
  std::vector<std::string> tabIDs;
  for (const auto &entry : _tabRecords) {
    tabIDs.push_back(entry.first);
    [entry.second.peerPage close];
    [entry.second.fairPlayBridge stop];
    [entry.second.protectedVideo reset];
  }
  for (const auto &tabID : tabIDs) {
    [self invalidateCloseRequestForTabID:ToNSString(tabID)];
  }
  _tabRecords.clear();
  [_smallWindowSweepTimer invalidate];
  _smallWindowSweepTimer = nil;
}

- (void)hostViewDidLayout {
  [self syncBrowserFrames];
}

- (void)syncBrowserFrames {
  [self layoutVisiblePanes:[self visiblePaneKeys]];
  [self layoutProtectedVideoPrompt];
  [self layoutProtectedVideos];
}

- (void)handleTitleChange:(NSString *)title forTabID:(NSString *)tabID {
  if (title.length == 0) {
    return;
  }

  [self.delegate browserTabController:self
                      didUpdateTabWithID:tabID
                                   title:title
                               urlString:nil
                        faviconURLString:nil];
}

- (void)handleAddressChange:(NSString *)urlString forTabID:(NSString *)tabID {
  if (urlString.length == 0) {
    return;
  }

  auto it = _tabRecords.find(ToStdString(tabID));
  if (it == _tabRecords.end() ||
      (it->second.isClosing && it->second.closeRequestID.empty()) ||
      !it->second.hasIssuedNavigation) {
    return;
  }

  if ([_protectedVideoPromptTabID isEqualToString:tabID] &&
      ![_protectedVideoPromptSite isEqualToString:[BrowserPageEnginePolicy siteForURLString:urlString]]) {
    [self dismissProtectedVideoPrompt];
  }
  // Before the first app load, the engine may report its empty bootstrap document.
  // After that load starts, forward every address, including redirects/back.
  [self.delegate browserTabController:self
                      didUpdateTabWithID:tabID
                                   title:nil
                               urlString:urlString
                        faviconURLString:nil];
}

- (void)handleFaviconURLChange:(NSString *)faviconURLString
                      forTabID:(NSString *)tabID {
  auto it = _tabRecords.find(ToStdString(tabID));
  if (it != _tabRecords.end()) {
    it->second.faviconURL = ToStdString(faviconURLString ?: @"");
  }
  [self.delegate browserTabController:self
                      didUpdateTabWithID:tabID
                                   title:nil
                               urlString:nil
                        faviconURLString:faviconURLString];
}

- (void)handleLoadingStateChangeForTabID:(NSString *)tabID
                               isLoading:(BOOL)isLoading {
  [self.delegate browserTabController:self
      didUpdateLoadingStateForTabWithID:tabID
                              isLoading:isLoading];
}

- (void)handleNavigationStateChangeForTabID:(NSString *)tabID
                                  canGoBack:(BOOL)canGoBack
                               canGoForward:(BOOL)canGoForward {
  auto it = _tabRecords.find(ToStdString(tabID));
  if (it != _tabRecords.end() && !it->second.engineBackURL.empty()) {
    canGoBack = YES;
  }
  [self.delegate browserTabController:self
      didUpdateNavigationStateForTabWithID:tabID
                                 canGoBack:canGoBack
                              canGoForward:canGoForward];
}

- (void)handleFindResultForTabID:(NSString *)tabID
                       matchCount:(NSInteger)matchCount
               activeMatchOrdinal:(NSInteger)activeMatchOrdinal
                      finalUpdate:(BOOL)finalUpdate {
  [self.delegate browserTabController:self
      didUpdateFindResultForTabWithID:tabID
                           matchCount:matchCount
                   activeMatchOrdinal:activeMatchOrdinal
                          finalUpdate:finalUpdate];
}

/// A tab a page opens; the window learns which tab it came from, to place it there.
- (NSString *)openTabWithURLString:(NSString *)urlString fromTabID:(NSString *)openerTabID makeActive:(BOOL)makeActive {
  NSString *tabID = [self createTabWithURLString:urlString
                                      makeActive:makeActive && ![_agentTabIDs containsObject:openerTabID]];
  id<BrowserTabControllerDelegate> delegate = self.delegate;
  if (openerTabID.length > 0 &&
      [delegate respondsToSelector:@selector(browserTabController:didOpenTabWithID:fromTabWithID:)]) {
    [delegate browserTabController:self didOpenTabWithID:tabID fromTabWithID:openerTabID];
  }
  return tabID;
}

- (void)updateBrowserVisibility {
  [self updateBrowserVisibilityFocusingActiveTab:YES];
}

/// Puts away the card of a tab that is no longer shown and brings back the
/// one of the tab that now is.
- (void)syncPeekCardsWithActiveTab {
  BrowserPeekSession *visible = _peekSessions[@(_peekCardSessionID)];
  if (visible != nil && !visible.closing && visible.ownerTabID != nil &&
      ![visible.ownerTabID isEqualToString:_activeTabID]) {
    visible.hiddenWithTab = YES;
    [visible.panel hideForOtherTab];
    _peekCardSessionID = 0;
  }
  NSWindow *window = _hostView.window;
  if (_peekCardSessionID == 0 && _activeTabID != nil && window != nil) {
    for (NSNumber *sessionID in _peekSessions) {
      BrowserPeekSession *session = _peekSessions[sessionID];
      if (session.standalone || session.closing || !session.hiddenWithTab ||
          ![session.ownerTabID isEqualToString:_activeTabID]) {
        continue;
      }
      session.hiddenWithTab = NO;
      _peekCardSessionID = sessionID.intValue;
      [session.panel showAgainOverWindow:window page:_hostView];
      break;
    }
  }
  [self reportPeekPages];
}

/// Tabs with a card, open or put away, and the address in it, for the sidebar.
- (void)reportPeekPages {
  NSMutableDictionary<NSString *, NSString *> *pages = [NSMutableDictionary dictionary];
  for (NSNumber *sessionID in _peekSessions) {
    BrowserPeekSession *session = _peekSessions[sessionID];
    if (!session.standalone && !session.closing && session.ownerTabID != nil) {
      pages[session.ownerTabID] = session.urlString ?: @"";
    }
  }
  if ([pages isEqualToDictionary:_reportedPeekPages ?: @{}]) {
    return;
  }
  _reportedPeekPages = [pages copy];
  id<BrowserTabControllerDelegate> delegate = self.delegate;
  if ([delegate respondsToSelector:@selector(browserTabController:didChangePeekPagesByTabID:)]) {
    [delegate browserTabController:self didChangePeekPagesByTabID:_reportedPeekPages];
  }
}

/// A tab's cards go with it.
- (void)closePeekSessionsOwnedByTabID:(NSString *)tabID {
  for (NSNumber *sessionID in _peekSessions.allKeys) {
    BrowserPeekSession *session = _peekSessions[sessionID];
    if ([session.ownerTabID isEqualToString:tabID]) {
      [self closePeekSession:sessionID.intValue];
    }
  }
}

- (NSWindow *)tabWindow {
  return _hostView.window;
}

// A Chromium page in OpenArc's window drops its compositor when hidden, so a
// page shown again draws nothing until its new compositor delivers a frame,
// a frame or two later. The page on screen stays on top of it until then, so
// a switch goes from one page straight to the other. Returns that page's key,
// or an empty one.
- (std::string)pageCoverKeyForVisibleKeys:(const std::vector<std::string> &)visibleKeys {
  BrowserTabHostView *hostView = _hostView;
  if (hostView == nil || visibleKeys.size() != 1) {
    return {};
  }
  auto incoming = _tabRecords.find(visibleKeys.front());
  NSView *incomingView = incoming != _tabRecords.end() ? PageViewForRecord(incoming->second) : nil;
  if (incomingView == nil || incomingView.superview != hostView) {
    return {};
  }
  // WebKit keeps a hidden page's drawing; Chromium pages wait for a frame.
  const bool waits = incomingView.hidden && !IsWebKitRecord(incoming->second);
  NSString *cover = [BrowserPageCover coverKeyForIncoming:ToNSString(incoming->first)
                                   incomingWaitsForFrame:waits
                                            pendingCover:ToNSString(_pageCoverKey)
                                         pendingIncoming:ToNSString(_pageCoverIncomingKey)
                                               shownPage:ToNSString(_shownPageKey)];
  auto it = cover != nil ? _tabRecords.find(ToStdString(cover)) : _tabRecords.end();
  if (it == _tabRecords.end() || it->second.isClosing) {
    return {};
  }
  NSView *coverView = PageViewForRecord(it->second);
  if (coverView == nil || coverView.hidden || coverView.superview != hostView) {
    return {};
  }
  return it->first;
}

// Puts the page about to be shown right below the cover while it is still
// hidden. Moving a shown Chromium page in the view tree takes it out of the
// window for a moment, which drops its compositor and its drawing.
- (void)placeIncomingPageBelowCover:(const std::string &)coverKey
                        visibleKeys:(const std::vector<std::string> &)visibleKeys {
  BrowserTabHostView *hostView = _hostView;
  auto cover = coverKey.empty() ? _tabRecords.end() : _tabRecords.find(coverKey);
  auto incoming = visibleKeys.size() == 1 ? _tabRecords.find(visibleKeys.front()) : _tabRecords.end();
  if (hostView == nil || cover == _tabRecords.end() || incoming == _tabRecords.end()) {
    return;
  }
  NSView *coverView = PageViewForRecord(cover->second);
  NSView *incomingView = PageViewForRecord(incoming->second);
  NSArray<NSView *> *subviews = hostView.subviews;
  const NSUInteger coverIndex = [subviews indexOfObjectIdenticalTo:coverView];
  const NSUInteger incomingIndex = [subviews indexOfObjectIdenticalTo:incomingView];
  if (incomingView.hidden && coverIndex != NSNotFound && incomingIndex != NSNotFound &&
      incomingIndex > coverIndex) {
    [hostView addSubview:incomingView positioned:NSWindowBelow relativeTo:coverView];
  }
}

// Watches the shown page for its first frame while a cover is on top of it;
// with no cover, records the page shown alone.
- (void)updatePageCover:(const std::string &)coverKey
            visibleKeys:(const std::vector<std::string> &)visibleKeys {
  auto cover = coverKey.empty() ? _tabRecords.end() : _tabRecords.find(coverKey);
  auto incoming = visibleKeys.size() == 1 ? _tabRecords.find(visibleKeys.front()) : _tabRecords.end();
  NSView *coverView = cover != _tabRecords.end() ? PageViewForRecord(cover->second) : nil;
  NSView *incomingView = incoming != _tabRecords.end() ? PageViewForRecord(incoming->second) : nil;
  BrowserTabHostView *hostView = _hostView;
  if (_fadingPageCover != nil) {
    if (coverView == _fadingPageCover && incoming->first == _pageCoverIncomingKey) {
      return;
    }
    [self stopFadingPageCover];
  }
  if (coverView == nil || incomingView == nil || hostView == nil) {
    [_pageFrameWatcher cancel];
    _pageCoverKey.clear();
    _pageCoverIncomingKey.clear();
    _shownPageKey = visibleKeys.size() == 1 ? visibleKeys.front() : std::string();
    return;
  }
  _pageCoverKey = coverKey;
  if (_pageCoverIncomingKey == incoming->first && _pageFrameWatcher.watchedPageView == incomingView) {
    return;
  }
  _pageCoverIncomingKey = incoming->first;
  __weak BrowserTabController *weakSelf = self;
  [_pageFrameWatcher watchPageView:incomingView
                           timeout:0.25
                        completion:^{
                          [weakSelf finishPageCover];
                        }];
}

// The shown page drew: the cover goes transparent and is hidden two frames
// later. Chromium drops a hidden page's compositor at once, and its drawing
// can vanish before the window shows the page hidden.
- (void)finishPageCover {
  auto cover = _pageCoverKey.empty() ? _tabRecords.end() : _tabRecords.find(_pageCoverKey);
  NSView *coverView = cover != _tabRecords.end() ? PageViewForRecord(cover->second) : nil;
  if (coverView == nil || _fadingPageCover != nil) {
    [self removePageCover];
    return;
  }
  _fadingPageCover = coverView;
  coverView.alphaValue = 0;
  __weak BrowserTabController *weakSelf = self;
  [_pageFrameWatcher waitForFramesOfView:coverView
                                 timeout:0.1
                              completion:^{
                                [weakSelf removePageCover];
                              }];
}

- (void)removePageCover {
  if (_pageCoverKey.empty()) {
    [self stopFadingPageCover];
    [self runAfterPageCoverBlocks];
    return;
  }
  _shownPageKey = _pageCoverIncomingKey;
  _pageCoverKey.clear();
  _pageCoverIncomingKey.clear();
  [self updateBrowserVisibilityFocusingActiveTab:NO];
  [self runAfterPageCoverBlocks];
}

- (void)stopFadingPageCover {
  _fadingPageCover.alphaValue = 1;
  _fadingPageCover = nil;
}

- (void)activateShownChromePage {
  dispatch_async(dispatch_get_main_queue(), ^{
    // Read the selection after layout. Keep the page behind a card from taking back Chrome's active tab.
    BrowserPeekSession *card = self->_peekSessions[@(self->_peekCardSessionID)];
    if (card != nil && !card.closing && !card.hiddenWithTab && [card.ownerTabID isEqualToString:self->_activeTabID]) {
      [card.chromePage setPageVisible:YES];
      return;
    }
    auto active = self->_tabRecords.find(ToStdString(self->_activeTabID));
    if (active != self->_tabRecords.end()) {
      [ChromePageOfRecord(active->second) setPageVisible:YES];
    }
  });
}

- (void)updateBrowserVisibilityFocusingActiveTab:(BOOL)focusActive {
  [self syncPeekCardsWithActiveTab];
  [self activateShownChromePage];
  const std::string activeKey = ToStdString(_activeTabID);
  const std::vector<std::string> visibleKeys = [self visiblePaneKeys];
  // Pages on screen show their background now; the color covers their area on
  // their next switch, before they draw again.
  for (auto &entry : _tabRecords) {
    NSView *pageView = PageViewForRecord(entry.second);
    if (pageView != nil && !pageView.hidden && pageView.superview == _hostView) {
      NSColor *color = [_pageBackdrop rememberColorOfPageView:pageView
                                                    URLString:ToNSString(entry.second.latestURL)];
      if (color != nil) {
        entry.second.pageBackgroundColor = color;
      }
    }
  }
  const std::string coverKey = [self pageCoverKeyForVisibleKeys:visibleKeys];
  for (auto &entry : _tabRecords) {
    if (std::find(visibleKeys.begin(), visibleKeys.end(), entry.first) !=
            visibleKeys.end() ||
        entry.first == coverKey) {
      continue;
    }

    NSView *browserView = PageViewForRecord(entry.second);
    if (browserView != nil) {
      const bool keptVisible = entry.second.keptVisibleForPictureInPicture;
      // The shown tab of another Space stays drawn below the page on screen, so
      // switching to it shows its page at once instead of a blank pane. Chromium
      // stops drawing into a hidden or transparent view. Split View leaves gaps
      // between panes that would show it, so only a single page keeps it.
      // A page an agent drives is kept drawn the same way, so it takes the engine's own input.
      NSString *entryID = ToNSString(entry.first);
      const bool warm = !keptVisible && visibleKeys.size() == 1 && !_activeTabClosedAwaitingSelection &&
                        ([_warmTabIDs containsObject:entryID] || [_agentTabIDs containsObject:entryID]);
      browserView.hidden = !keptVisible && !warm;
      if (keptVisible || warm) {
        [browserView.superview addSubview:browserView positioned:NSWindowBelow relativeTo:nil];
      }
      if (warm && _hostView != nil) {
        SyncPageViewFrame(_hostView, browserView);
      }
    }
  }

  [self placeIncomingPageBelowCover:coverKey visibleKeys:visibleKeys];
  for (const auto &key : visibleKeys) {
    auto it = _tabRecords.find(key);
    if (it == _tabRecords.end()) {
      continue;
    }
    NSView *browserView = PageViewForRecord(it->second);
    if (browserView != nil) {
      browserView.hidden = NO;
    }
  }
  [self layoutVisiblePanes:visibleKeys];
  [self updatePageCover:coverKey visibleKeys:visibleKeys];
  [self layoutProtectedVideoPrompt];
  [self layoutProtectedVideos];

  auto activeIt = _tabRecords.find(activeKey);
  if (activeIt == _tabRecords.end()) {
    return;
  }

  if (focusActive && activeIt->second.peerPage != nil) {
    [activeIt->second.peerPage focus];
  }
}

@end

namespace {

NSEventModifierFlags gLastClickModifierFlags = 0;
NSTimeInterval gLastClickUptime = -1;

/// Records the keys held at each click in the app's windows.
void WatchClickModifiers() {
  static dispatch_once_t once;
  dispatch_once(&once, ^{
    [NSEvent addLocalMonitorForEventsMatchingMask:NSEventMaskLeftMouseUp | NSEventMaskOtherMouseUp
                                          handler:^NSEvent *(NSEvent *event) {
                                            gLastClickModifierFlags = event.modifierFlags;
                                            gLastClickUptime = event.timestamp;
                                            return event;
                                          }];
  });
}

/// Chromium's dialogs over a page, such as print preview, appear centered on
/// the window; they move once to the middle of the page they belong to.
void CenterPageModalWindowsOver(NSView *pageView) {
  static NSHashTable<NSView *> *pageViews = [NSHashTable weakObjectsHashTable];
  static NSHashTable<NSWindow *> *placed = [NSHashTable weakObjectsHashTable];
  [pageViews addObject:pageView];
  static dispatch_once_t once;
  dispatch_once(&once, ^{
    [NSNotificationCenter.defaultCenter
        addObserverForName:NSWindowDidBecomeKeyNotification
                    object:nil
                     queue:NSOperationQueue.mainQueue
                usingBlock:^(NSNotification *note) {
      NSWindow *dialog = note.object;
      if ([placed containsObject:dialog] ||
          ![NSStringFromClass(dialog.class) containsString:@"NativeWidgetMacNSWindow"] ||
          [dialog.title hasPrefix:@"DevTools"]) {
        return;
      }
      for (NSView *view in pageViews) {
        NSWindow *window = view.window;
        // Only a dialog Chromium centered on the window moves; a bubble (Save address? on the Chrome engine)
        // stays at its anchor, or it jumped to the page's middle when first clicked.
        if (window == nil || view.hiddenOrHasHiddenAncestor || !NSContainsRect(window.frame, dialog.frame) ||
            fabs(NSMidX(dialog.frame) - NSMidX(window.frame)) > 1) {
          continue;
        }
        NSRect page = [window convertRectToScreen:[view convertRect:view.bounds toView:nil]];
        NSRect frame = dialog.frame;
        frame.origin.x = round(NSMidX(page) - frame.size.width / 2);
        frame.origin.y = round(NSMidY(page) - frame.size.height / 2);
        [dialog setFrameOrigin:frame.origin];
        [placed addObject:dialog];
        return;
      }
    }];
  });
}

/// An Option-Command-click on a link, which opens it in a small window when Settings says so.
bool IsOptionCommandClick(NSInteger disposition, bool user_gesture) {
  if (!user_gesture ||
      (disposition != kDispositionNewBackgroundTab && disposition != kDispositionNewForegroundTab) ||
      !BrowserPeekSettings.opensOptionCommandClicksInLittleWindow) {
    return false;
  }
  // The keys held at the click, which the page may act on later; a link opened
  // from the keyboard uses the keys held now.
  const NSTimeInterval now = NSProcessInfo.processInfo.systemUptime;
  const NSEventModifierFlags flags =
      now - gLastClickUptime < 1 ? gLastClickModifierFlags : NSEvent.modifierFlags;
  return (flags & NSEventModifierFlagOption) != 0 && (flags & NSEventModifierFlagCommand) != 0;
}

static NSString *g_page_start_script = nil;
static NSArray<NSString *> *_Nonnull (^g_boost_scripts_provider)(NSString *) = nil;
static NSArray<NSString *> *_Nonnull (^g_user_scripts_provider)(BOOL, BOOL) = nil;

/// The Web Store names Chrome on its buttons and asks every other browser to switch to it.
static const char kWebStoreScript[] = R"JS((function(){
if(window.__openArcWebStore)return;window.__openArcWebStore=true;
var names=[[/Add to Chrome/g,'Add to OpenArc'],[/Remove from Chrome/g,'Remove from OpenArc']];
function hide(element){
  while(element.parentElement&&element.parentElement!==document.body&&element.parentElement.textContent.length<140)element=element.parentElement;
  element.style.setProperty('display','none','important');
}
function fix(root){
  var walker=document.createTreeWalker(root,NodeFilter.SHOW_TEXT),node;
  while(node=walker.nextNode()){
    var text=node.nodeValue;
    if(text.indexOf('Chrome')<0)continue;
    if(text.indexOf('Switch to Chrome')>=0){hide(node.parentElement);continue;}
    for(var i=0;i<names.length;i++)text=text.replace(names[i][0],names[i][1]);
    if(text!==node.nodeValue)node.nodeValue=text;
  }
}
function start(){
  fix(document.documentElement);
  new MutationObserver(function(list){
    for(var i=0;i<list.length;i++){
      var m=list[i];
      if(m.type==='characterData'){fix(m.target.parentNode||document.documentElement);}
      else for(var j=0;j<m.addedNodes.length;j++){
        var n=m.addedNodes[j];
        fix(n.nodeType===1?n:(n.parentNode||document.documentElement));
      }
    }
  }).observe(document,{childList:true,subtree:true,characterData:true});
}
if(document.documentElement)start();else document.addEventListener('readystatechange',start,{once:true});
})();)JS";

/// The scripts a new document runs as it starts, in order, on the Chrome engine. The page itself also runs
/// `loadStart` (a tab's, nil for Peek), the shared theme, the Web Store's renaming and, on the engine's own pages,
/// OpenArc's icon; every frame runs the filter lists' hiding styles and the site's Boost. Incognito pages run no
/// Boost.
NSArray<NSString *> *DocumentStartScripts(BrowserTabController *controller,
                                          NSString *_Nullable loadStart,
                                          NSString *frameURL,
                                          NSString *documentURL,
                                          BOOL isMainFrame) {
  NSMutableArray<NSString *> *scripts = [NSMutableArray array];
  if (isMainFrame) {
    if (loadStart.length > 0) {
      [scripts addObject:loadStart];
    }
    NSString *start = BrowserPageScripts.pageStartScript;
    if (start.length > 0) {
      [scripts addObject:start];
    }
    if (!controller.usesEphemeralRequestContext) {
      [scripts addObject:BrowserProtocolHandlers.pageScript];
    }
    NSURLComponents *components = [NSURLComponents componentsWithString:frameURL];
    if ([components.host isEqualToString:@"chromewebstore.google.com"]) {
      [scripts addObject:@(kWebStoreScript)];
    }
    NSString *logo = BrowserProductLogo.dataURL;
    if ([components.scheme isEqualToString:@"chrome"] && logo != nil) {
      [scripts addObject:[BrowserProductLogo scriptWithDataURL:logo]];
    }
  }
  NSString *hiding = [BrowserContentBlockingBridge hidingScriptForFrameURLString:frameURL
                                                               documentURLString:documentURL
                                                                     isMainFrame:isMainFrame];
  if (hiding.length > 0) {
    [scripts addObject:hiding];
  }
  if (g_boost_scripts_provider && !controller.usesEphemeralRequestContext) {
    [scripts addObjectsFromArray:g_boost_scripts_provider(frameURL)];
  }
  if (g_user_scripts_provider && !controller.usesEphemeralRequestContext) {
    [scripts addObjectsFromArray:g_user_scripts_provider(isMainFrame, NO)];
  }
  return scripts;
}

}  // namespace

@implementation BrowserPageScripts

+ (NSString *)pageStartScript {
  return g_page_start_script;
}

+ (void)setPageStartScript:(NSString *)pageStartScript {
  g_page_start_script = [pageStartScript copy];
}

+ (NSArray<NSString *> *_Nonnull (^)(NSString *))boostScriptsProvider {
  return g_boost_scripts_provider;
}

+ (void)setBoostScriptsProvider:(NSArray<NSString *> *_Nonnull (^)(NSString *))boostScriptsProvider {
  g_boost_scripts_provider = [boostScriptsProvider copy];
}

+ (NSArray<NSString *> *_Nonnull (^)(BOOL, BOOL))userScriptsProvider {
  return g_user_scripts_provider;
}

+ (void)setUserScriptsProvider:(NSArray<NSString *> *_Nonnull (^)(BOOL, BOOL))userScriptsProvider {
  g_user_scripts_provider = [userScriptsProvider copy];
}

@end
