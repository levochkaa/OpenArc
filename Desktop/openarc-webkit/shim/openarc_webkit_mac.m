// WebKit pages for the GPUI shell on macOS: one WKWebView per page, filling the shell's page container, set up and
// driven as the Mac app's `BrowserWebKitPage` (Sources/Browser/WebKit/BrowserWebKitPage.swift) drives its own. Every
// function runs on the main thread. The events mirror the Chrome engine layer's
// (Desktop/openarc-chrome/shim/openarc_chrome_mac.mm).

#import <Cocoa/Cocoa.h>
#import <CommonCrypto/CommonDigest.h>
#import <WebKit/WebKit.h>
#import <objc/message.h>

#include <stdint.h>

typedef uint64_t oa_page_id;

typedef struct oa_webkit_callbacks {
  void* context;
  void (*page_created)(void* context, oa_page_id page);
  void (*address_changed)(void* context, oa_page_id page, const char* url);
  void (*title_changed)(void* context, oa_page_id page, const char* title);
  void (*loading_changed)(void* context, oa_page_id page, bool loading, bool can_go_back, bool can_go_forward);
  void (*open_requested)(void* context, oa_page_id opener, const char* url, bool foreground);
  void (*page_closed)(void* context, oa_page_id page);
  void (*favicon_changed)(void* context, oa_page_id page, const char* url);
  void (*page_focused)(void* context, oa_page_id page);
  void (*page_opened)(void* context, oa_page_id opener, oa_page_id page, const char* url, bool foreground);
  void (*find_result)(void* context, oa_page_id page, int64_t matches, int64_t active);
  void (*media_changed)(void* context, oa_page_id page, bool audible, bool playing, bool paused, bool video,
                        const char* title);
  void (*picture_in_picture_changed)(void* context, oa_page_id page, bool active);
  void (*capture_changed)(void* context, oa_page_id page, bool video, bool audio);
  void (*status_changed)(void* context, oa_page_id page, const char* url);
  void (*permission_requested)(void* context, oa_page_id page, uint64_t prompt, const char* origin,
                               const char* kinds);
  void (*permission_withdrawn)(void* context, oa_page_id page, uint64_t prompt);
  void (*download_updated)(void* context, oa_page_id page, uint32_t download, const char* file_name, const char* url,
                           const char* path, int64_t received_bytes, int64_t total_bytes, int64_t bytes_per_second,
                           int state, const char* profile_path);
  // The scripts a frame's new document runs as it starts, handed to `add` one by one with `list`.
  void (*document_scripts)(void* context, oa_page_id page, const char* frame_url, const char* document_url,
                           bool main_frame, void (*add)(void* list, const char* script), void* list);
  // The blocker's lists (names given to oa_webkit_set_content_rules) for a page at `url`, handed to `add`.
  void (*content_rule_lists)(void* context, oa_page_id page, const char* url, void (*add)(void* list, const char* name),
                             void* list);
  // The page of an internal address (`openarc://`, `chrome://`): its HTML handed to `add`, and its status code; 0
  // when the shell took the address itself (the passwords page's Open Settings).
  int (*internal_page)(void* context, const char* url, void (*add)(void* list, const char* html), void* list);
  void (*security_changed)(void* context, oa_page_id page, const char* url, int level);
  bool (*app_link)(oa_page_id page, const char* url);
} oa_webkit_callbacks;

/// The shell's prompts and downloads carry these bits, so it tells WebKit's apart from other engines'.
static const uint64_t kPromptTag = 1ull << 40;
static const uint32_t kDownloadTag = 0x40000000u;
/// WebKit counts up to this many matches; past it, the bar shows this many.
static const NSUInteger kFindMaxCount = 1000;
/// `_WKFindOptions`.
static const NSUInteger kFindCaseInsensitive = 1 << 0;
static const NSUInteger kFindBackwards = 1 << 3;
static const NSUInteger kFindWrapAround = 1 << 4;
static const NSUInteger kFindDetermineMatchIndex = 1 << 9;

static NSString* const kMediaMessage = @"openArcMedia";
static NSString* const kPrintMessage = @"openArcPrint";

@class OpenArcShellWebKitPage;

void oa_webkit_page_print(oa_page_id page);
void oa_webkit_page_close(oa_page_id page);
void oa_webkit_page_load(oa_page_id page, const char* url);
void oa_webkit_page_command(oa_page_id page, int command);
static void AddText(void* list, const char* text);

static oa_webkit_callbacks g_callbacks;
/// Whether a clicked link goes to Peek instead of its pinned tab's page; the shell opens the card itself.
static bool (*g_peeks_link)(void* context, oa_page_id page, const char* from, const char* url);
static void* g_peeks_link_context;

void oa_webkit_set_peeks_link(bool (*decide)(void* context, oa_page_id page, const char* from, const char* url),
                              void* context) {
  g_peeks_link = decide;
  g_peeks_link_context = context;
}
static oa_page_id g_next_page = 1;
static uint64_t g_next_prompt = 1;
static NSMutableDictionary<NSNumber*, OpenArcShellWebKitPage*>* g_pages;
static NSMutableDictionary<NSUUID*, WKWebsiteDataStore*>* g_stores;
static WKWebsiteDataStore* g_ephemeral_store;
static NSMutableDictionary<NSString*, WKContentRuleList*>* g_rule_lists;
static NSString* g_dialog_ok = @"OK";
static NSString* g_dialog_cancel = @"Cancel";
static NSString* g_dialog_title = @"This page says";

static const char* Text(NSString* text) {
  return text.UTF8String ?: "";
}

static NSString* String(const char* text) {
  return text ? [NSString stringWithUTF8String:text] ?: @"" : @"";
}

static NSData* PNGData(NSImage* image) {
  CGImageRef cgImage = [image CGImageForProposedRect:NULL context:nil hints:nil];
  if (!cgImage) {
    return nil;
  }
  return [[[NSBitmapImageRep alloc] initWithCGImage:cgImage] representationUsingType:NSBitmapImageFileTypePNG
                                                                           properties:@{}];
}

static NSString* JSONText(id object) {
  if (!object || ![NSJSONSerialization isValidJSONObject:object]) {
    return nil;
  }
  NSData* data = [NSJSONSerialization dataWithJSONObject:object options:0 error:nil];
  return data ? [[NSString alloc] initWithData:data encoding:NSUTF8StringEncoding] : nil;
}

static NSString* JSONLiteral(NSString* string) {
  NSData* data = [NSJSONSerialization dataWithJSONObject:string ?: @""
                                                 options:NSJSONWritingFragmentsAllowed
                                                   error:nil];
  return data ? [[NSString alloc] initWithData:data encoding:NSUTF8StringEncoding] : @"\"\"";
}

/// A script's value as text, as `BrowserWebKitPage.text(of:)` gives it.
static NSString* ValueText(id value) {
  if (!value || value == NSNull.null) {
    return nil;
  }
  if ([value isKindOfClass:NSString.class]) {
    return value;
  }
  if ([value isKindOfClass:NSNumber.class]) {
    return [value stringValue];
  }
  NSData* data = [NSJSONSerialization dataWithJSONObject:value options:NSJSONWritingFragmentsAllowed error:nil];
  return data ? [[NSString alloc] initWithData:data encoding:NSUTF8StringEncoding] : nil;
}

/// `scheme://host[:port]` of a security origin.
static NSString* OriginText(WKSecurityOrigin* origin) {
  NSString* text = [NSString stringWithFormat:@"%@://%@", origin.protocol, origin.host];
  return origin.port ? [text stringByAppendingFormat:@":%ld", (long)origin.port] : text;
}

/// A UUID made from the profile's data path, the same on every launch and the same as the Mac app's
/// (`BrowserWebKitPage.storeIdentifier(forProfileKey:)`), so both interfaces open one store.
static NSUUID* StoreIdentifier(NSString* profileKey) {
  NSData* data = [[@"openarc.webkit." stringByAppendingString:profileKey] dataUsingEncoding:NSUTF8StringEncoding];
  uint8_t digest[CC_SHA256_DIGEST_LENGTH];
  CC_SHA256(data.bytes, (CC_LONG)data.length, digest);
  digest[6] = (digest[6] & 0x0F) | 0x50;
  digest[8] = (digest[8] & 0x3F) | 0x80;
  return [[NSUUID alloc] initWithUUIDBytes:digest];
}

static WKWebsiteDataStore* DataStore(NSString* profileKey) {
  if (profileKey.length == 0) {
    return WKWebsiteDataStore.defaultDataStore;
  }
  NSUUID* identifier = StoreIdentifier(profileKey);
  if (!g_stores) {
    g_stores = [NSMutableDictionary dictionary];
  }
  WKWebsiteDataStore* store = g_stores[identifier];
  if (!store) {
    if (@available(macOS 14.0, *)) {
      store = [WKWebsiteDataStore dataStoreForIdentifier:identifier];
    } else {
      // macOS 13 keeps one persistent store per app: another profile's pages get their own store for this run, so
      // they never share its cookies, and sign in again after a restart.
      store = WKWebsiteDataStore.nonPersistentDataStore;
    }
    g_stores[identifier] = store;
  }
  return store;
}

/// The version WebKit pages name in their user agent, as Safari does, so sites serve them what they serve Safari.
static NSString* SafariApplicationName(void) {
  static NSString* name;
  if (!name) {
    NSBundle* safari = [NSBundle bundleWithPath:@"/Applications/Safari.app"];
    NSString* version = [safari objectForInfoDictionaryKey:@"CFBundleShortVersionString"];
    if (!version) {
      version = [NSString stringWithFormat:@"%ld.0", (long)NSProcessInfo.processInfo.operatingSystemVersion.majorVersion];
    }
    name = [NSString stringWithFormat:@"Version/%@ Safari/605.1.15", version];
  }
  return name;
}

@protocol OpenArcWebKitDownloadLocation
+ (NSString*)directoryForProfilePath:(NSString*)profile;
@end

static NSString* DownloadDirectory(NSString* profile) {
  Class<OpenArcWebKitDownloadLocation> location =
      (Class<OpenArcWebKitDownloadLocation>)NSClassFromString(@"BrowserDownloadLocation");
  if ([(Class)location respondsToSelector:@selector(directoryForProfilePath:)]) {
    return [location directoryForProfilePath:profile];
  }
  // Standalone, the active Space's folder may belong to another profile. Only the app-wide fallback is safe.
  NSString* custom = [NSUserDefaults.standardUserDefaults stringForKey:@"browser.settings.downloadDirectoryPath"];
  BOOL isDirectory = NO;
  if (custom.length && [NSFileManager.defaultManager fileExistsAtPath:custom isDirectory:&isDirectory] && isDirectory) {
    return custom;
  }
  NSURL* downloads = [NSFileManager.defaultManager URLsForDirectory:NSDownloadsDirectory
                                                          inDomains:NSUserDomainMask].firstObject;
  return downloads.path ?: NSTemporaryDirectory();
}

/// Serves `openarc://` and `chrome://` addresses from the shell, as the Mac app's `BrowserWebKitInternalPages` does.
@interface OpenArcShellWebKitInternalPages : NSObject <WKURLSchemeHandler>
@end

@implementation OpenArcShellWebKitInternalPages

- (void)webView:(WKWebView*)webView startURLSchemeTask:(id<WKURLSchemeTask>)task {
  NSURL* url = task.request.URL;
  if (!url || !g_callbacks.internal_page) {
    [task didFailWithError:[NSError errorWithDomain:NSURLErrorDomain code:NSURLErrorBadURL userInfo:nil]];
    return;
  }
  NSMutableArray<NSString*>* parts = [NSMutableArray array];
  const int status = g_callbacks.internal_page(g_callbacks.context, Text(url.absoluteString), AddText,
                                               (__bridge void*)parts);
  // A link the shell takes leaves the page where it was: no content.
  NSData* body = status == 0 ? [NSData data] : [[parts componentsJoinedByString:@""] dataUsingEncoding:NSUTF8StringEncoding];
  NSHTTPURLResponse* response = [[NSHTTPURLResponse alloc]
       initWithURL:url
        statusCode:status == 0 ? 204 : status
       HTTPVersion:@"HTTP/1.1"
      headerFields:@{
        @"Content-Type" : @"text/html; charset=utf-8",
        @"Content-Length" : [NSString stringWithFormat:@"%lu", (unsigned long)body.length]
      }];
  [task didReceiveResponse:response];
  [task didReceiveData:body];
  [task didFinish];
}

- (void)webView:(WKWebView*)webView stopURLSchemeTask:(id<WKURLSchemeTask>)task {
}

@end

static WKWebViewConfiguration* NewConfiguration(WKWebsiteDataStore* store) {
  WKWebViewConfiguration* configuration = [[WKWebViewConfiguration alloc] init];
  configuration.websiteDataStore = store;
  configuration.mediaTypesRequiringUserActionForPlayback = WKAudiovisualMediaTypeNone;
  configuration.allowsAirPlayForMediaPlayback = YES;
  configuration.preferences.elementFullscreenEnabled = YES;
  configuration.preferences.fraudulentWebsiteWarningEnabled = YES;
  configuration.preferences.javaScriptCanOpenWindowsAutomatically = NO;
  configuration.defaultWebpagePreferences.preferredContentMode = WKContentModeDesktop;
  // The app's own addresses; a popup's configuration is a copy of its opener's, handlers included.
  static OpenArcShellWebKitInternalPages* internalPages;
  if (!internalPages) {
    internalPages = [[OpenArcShellWebKitInternalPages alloc] init];
  }
  for (NSString* scheme in @[ @"openarc", @"chrome" ]) {
    [configuration setURLSchemeHandler:internalPages forURLScheme:scheme];
  }
  // Web Inspector opens from the page (View ▸ Developer, the page menu's Inspect Element), as Chromium's tools do.
  @try {
    [configuration.preferences setValue:@YES forKey:@"developerExtrasEnabled"];
  } @catch (NSException* exception) {
  }
  // WKWebView on the Mac turns Picture in Picture off unless asked (`_setAllowsPictureInPictureMediaPlayback:`, as
  // the Mac app's `BrowserWebKitPage` sets it); without it no video supports the mode.
  @try {
    [configuration.preferences setValue:@YES forKey:@"allowsPictureInPictureMediaPlayback"];
  } @catch (NSException* exception) {
  }
  return configuration;
}

/// Reports the page's media to the sidebar, as the Chromium pages' observer does, and answers the sidebar's controls
/// through a property only this layer knows the name of: `BrowserWebKitPage.mediaObserverScript`, which also reports
/// Picture in Picture.
static NSString* MediaObserverScript(NSString* token) {
  return [NSString stringWithFormat:@"(() => {\n"
                                     "  'use strict';\n"
                                     "  if (window.top !== window) return;\n"
                                     "  const post = (state) => { try { window.webkit.messageHandlers.%@.postMessage(state); } catch (e) {} };\n"
                                     "  const proto = HTMLMediaElement.prototype;\n"
                                     "  const nativePlay = proto.play;\n"
                                     "  const tracked = new Set();\n"
                                     "  let volume = 1;\n"
                                     "  let last = '';\n"
                                     "  let timer = 0;\n"
                                     "  const actions = new Map();\n"
                                     "  const session = navigator.mediaSession;\n"
                                     "  if (session && typeof session.setActionHandler === 'function') {\n"
                                     "    const nativeSet = session.setActionHandler;\n"
                                     "    session.setActionHandler = function (action, handler) {\n"
                                     "      if (handler) actions.set(action, handler); else actions.delete(action);\n"
                                     "      return nativeSet.call(this, action, handler);\n"
                                     "    };\n"
                                     "  }\n"
                                     "  function evaluate() {\n"
                                     "    let playing = false, paused = false, audible = false, video = false;\n"
                                     "    for (const media of tracked) {\n"
                                     "      if (!media.isConnected && media.paused) { tracked.delete(media); continue; }\n"
                                     "      if (!media.paused && !media.ended) {\n"
                                     "        playing = true;\n"
                                     "        audible = audible || (!media.muted && media.volume > 0);\n"
                                     "        video = video || (media instanceof HTMLVideoElement && media.videoWidth > 0);\n"
                                     "      } else if (!media.ended && media.currentTime > 0) {\n"
                                     "        paused = true;\n"
                                     "      }\n"
                                     "    }\n"
                                     "    const metadata = session && session.metadata;\n"
                                     "    const state = [audible, playing, paused && !playing, video, metadata && metadata.title ? String(metadata.title) : ''];\n"
                                     "    const key = JSON.stringify(state);\n"
                                     "    if (key !== last) { last = key; post(state); }\n"
                                     "    clearTimeout(timer);\n"
                                     "    timer = playing ? setTimeout(evaluate, 1000) : 0;\n"
                                     "  }\n"
                                     "  function track(media) {\n"
                                     "    if (!(media instanceof HTMLMediaElement)) return;\n"
                                     "    if (!tracked.has(media)) {\n"
                                     "      tracked.add(media);\n"
                                     "      for (const type of ['play', 'playing', 'pause', 'ended', 'volumechange', 'emptied']) media.addEventListener(type, () => queueMicrotask(evaluate));\n"
                                     "      if (volume !== 1) media.volume = Math.min(1, media.volume * volume);\n"
                                     "    }\n"
                                     "    queueMicrotask(evaluate);\n"
                                     "  }\n"
                                     "  proto.play = function () { track(this); return nativePlay.apply(this, arguments); };\n"
                                     "  addEventListener('play', (event) => track(event.target), true);\n"
                                     "  addEventListener('playing', (event) => track(event.target), true);\n"
                                     "  addEventListener('webkitpresentationmodechanged', (event) => {\n"
                                     "    const mode = event.target && event.target.webkitPresentationMode;\n"
                                     "    if (mode) post({ pictureInPicture: mode === 'picture-in-picture' });\n"
                                     "  }, true);\n"
                                     "  Object.defineProperty(window, '%@', { value: (action, argument) => {\n"
                                     "    if (action === 'volume') {\n"
                                     "      volume = argument;\n"
                                     "      for (const media of tracked) media.volume = Math.min(1, argument);\n"
                                     "      return;\n"
                                     "    }\n"
                                     "    const handler = actions.get(action);\n"
                                     "    if (handler) { handler({ action }); return; }\n"
                                     "    for (const media of tracked) {\n"
                                     "      if (action === 'pause' && !media.paused) media.pause();\n"
                                     "      if (action === 'play' && media.paused && media.currentTime > 0) nativePlay.call(media).catch(() => {});\n"
                                     "    }\n"
                                     "  } });\n"
                                     "})();",
                                    kMediaMessage, token];
}

/// Hands `window.print()` to the layer, which shows the same print panel as File › Print: WKWebView has no public
/// delegate call for it.
static NSString* PrintScript(void) {
  return [NSString stringWithFormat:@"(() => {\n"
                                     "  'use strict';\n"
                                     "  if (window.top !== window) return;\n"
                                     "  const print = function () { try { window.webkit.messageHandlers.%@.postMessage(null); } catch (e) {} };\n"
                                     "  Object.defineProperty(window, 'print', { value: print, configurable: true, writable: true });\n"
                                     "})();",
                                    kPrintMessage];
}

@interface NSObject (OpenArcShellWebKitPrivate)
- (void)_findString:(NSString*)string options:(NSUInteger)options maxCount:(NSUInteger)count;
- (void)_setFindDelegate:(id)delegate;
- (void)_setPageMuted:(NSUInteger)state;
- (pid_t)_webProcessIdentifier;
- (id)_inspector;
- (void)show;
- (void)close;
- (void)showConsole;
- (BOOL)isVisible;
- (NSURL*)absoluteLinkURL;
- (void)_doAfterNextPresentationUpdate:(void (^)(void))block;
@end

/// Holds the page weakly: WebKit keeps its message handlers alive.
@interface OpenArcShellWebKitMessageProxy : NSObject <WKScriptMessageHandler>
@property(nonatomic, weak) OpenArcShellWebKitPage* page;
@end

/// The page's view: text edits keep their own undo, and taking the keyboard tells the shell.
@interface OpenArcShellWebKitWebView : WKWebView
@property(nonatomic, weak) OpenArcShellWebKitPage* page;
@property(nonatomic, strong) NSUndoManager* pageUndoManager;
@end

/// Saves files WebKit pages download into the download folder, under a name not yet taken, and reports them as the
/// Chrome layer reports its own (`BrowserWebKitDownloads`).
@interface OpenArcShellWebKitDownloads : NSObject <WKDownloadDelegate>
+ (instancetype)shared;
- (void)start:(WKDownload*)download page:(OpenArcShellWebKitPage*)page;
- (void)cancel:(uint32_t)identifier;
@end

/// One page: its view, and what it reports.
/// The world the find scripts keep their match in, apart from the page's and the other tools'. One object for the
/// app: a world asked for by its name again did not show what an earlier script had left in `window`.
static WKContentWorld* FindWorld(void) {
  static WKContentWorld* world;
  static dispatch_once_t once;
  dispatch_once(&once, ^{
    world = [WKContentWorld worldWithName:@"OpenArcFind"];
  });
  return world;
}

// Keep appearance settings and the script's state out of the page's script world.
static WKContentWorld* AppearanceWorld(void) {
  static WKContentWorld* world;
  static dispatch_once_t once;
  dispatch_once(&once, ^{
    world = [WKContentWorld worldWithName:@"OpenArcAdaptiveDarkMode"];
  });
  return world;
}

static NSString* AppearanceScript(void) {
  static NSString* source;
  static dispatch_once_t once;
  dispatch_once(&once, ^{
    NSURL* url = [NSBundle.mainBundle URLForResource:@"OpenArcAdaptiveDarkMode" withExtension:@"js"];
    if (url) {
      source = [NSString stringWithContentsOfURL:url encoding:NSUTF8StringEncoding error:nil];
    }
  });
  return source;
}

@interface OpenArcShellWebKitPage : NSObject <WKUIDelegate, WKNavigationDelegate>
@property(nonatomic) oa_page_id pageID;
@property(nonatomic, copy) NSString* downloadProfile;
@property(nonatomic) BOOL privateDownloads;
@property(nonatomic, strong) OpenArcShellWebKitWebView* webView;
@property(nonatomic, copy) NSString* mediaToken;
@property(nonatomic, strong) NSMutableArray<WKFrameInfo*>* appearanceFrames;
@property(nonatomic) BOOL closed;
/// Prompts this page asked the shell for and that wait for an answer.
@property(nonatomic, strong) NSMutableSet<NSNumber*>* prompts;
/// The scripts of the main frame's next document, and those of its frames, from the shell.
@property(nonatomic, strong) NSMutableArray<WKUserScript*>* frameScripts;
/// The `view-source:` address whose page this page shows now, loaded from the source the layer fetched.
@property(nonatomic, copy) NSString* sourceAddress;
/// Find: the query the bar searches now, its number, the match it selected counted from 1, the finds sent to
/// WebKit whose result has not come back (oldest first), and a count that moves when find stops.
@property(nonatomic, copy) NSString* findText;
@property(nonatomic) NSInteger findSession;
@property(nonatomic) NSInteger findOrdinal;
@property(nonatomic) NSInteger findGeneration;
@property(nonatomic, strong) NSMutableArray<NSDictionary*>* pendingFinds;
/// The extensions of its profile, when it runs any.
@property(nonatomic, strong) id extensionHost;
@end

/// One profile's extensions for its WebKit pages, as the Mac app's `BrowserWebKitExtensionHost`
/// (Sources/Browser/WebKit/BrowserWebKitExtensions.swift): the shell hands it the extensions to run
/// (`oa_webkit_set_extensions`), and the profile's pages are the tabs of two extension windows, normal and private.
API_AVAILABLE(macos(15.4))
@interface OpenArcShellExtensionHost : NSObject <WKWebExtensionControllerDelegate>
@property(nonatomic, readonly) WKWebExtensionController* controller;
- (void)registerPage:(OpenArcShellWebKitPage*)page;
- (void)unregisterPage:(OpenArcShellWebKitPage*)page;
- (void)focusPage:(OpenArcShellWebKitPage*)page;
- (void)page:(OpenArcShellWebKitPage*)page changed:(WKWebExtensionTabChangedProperties)properties;
@end

static NSArray<NSString*>* ObservedKeys(void) {
  return @[ @"title", @"URL", @"loading", @"canGoBack", @"canGoForward", @"cameraCaptureState",
            @"microphoneCaptureState", @"hasOnlySecureContent", @"serverTrust" ];
}

static void AddText(void* list, const char* text) {
  NSString* value = text ? [NSString stringWithUTF8String:text] : nil;
  if (value.length > 0) {
    [(__bridge NSMutableArray<NSString*>*)list addObject:value];
  }
}

// The decisions waiting for the shell's prompts, by prompt.
static NSMutableDictionary<NSNumber*, void (^)(int)>* g_prompt_decisions;
static NSMutableDictionary<NSNumber*, NSNumber*>* g_prompt_pages;

@implementation OpenArcShellWebKitMessageProxy

- (void)userContentController:(WKUserContentController*)controller didReceiveScriptMessage:(WKScriptMessage*)message {
  OpenArcShellWebKitPage* page = self.page;
  if (!page || page.closed) {
    return;
  }
  if ([message.name isEqualToString:@"openArcAdaptiveDarkMode"]) {
    if ([message.body isEqual:@"ready"]) {
      if (message.frameInfo.isMainFrame) {
        [page.appearanceFrames removeAllObjects];
      } else if (page.appearanceFrames.count < 64) {
        [page.appearanceFrames addObject:message.frameInfo];
      }
    }
    return;
  }
  if (!message.frameInfo.isMainFrame) {
    return;
  }
  if ([message.name isEqualToString:kPrintMessage]) {
    oa_webkit_page_print(page.pageID);
    return;
  }
  id body = message.body;
  if ([body isKindOfClass:NSDictionary.class]) {
    if (g_callbacks.picture_in_picture_changed) {
      g_callbacks.picture_in_picture_changed(g_callbacks.context, page.pageID,
                                             [body[@"pictureInPicture"] boolValue]);
    }
    return;
  }
  if (![body isKindOfClass:NSArray.class] || [body count] != 5 || !g_callbacks.media_changed) {
    return;
  }
  NSArray* values = body;
  NSString* title = [values[4] isKindOfClass:NSString.class] ? values[4] : @"";
  g_callbacks.media_changed(g_callbacks.context, page.pageID, [values[0] boolValue], [values[1] boolValue],
                            [values[2] boolValue], [values[3] boolValue], Text(title));
}

@end

@implementation OpenArcShellWebKitWebView {
  // The width of the frame on screen while WebKit draws another, 0 when it shows the view's own, and that wait's number.
  CGFloat _shownWidth;
  NSUInteger _wait;
}

/// WebKit shows a new size a few frames late, and until then the older frame stands at the view's left edge. While the
/// sidebar moves that edge and the right one stays (`openArcTrailingContents`, set by the page's container), the view
/// stands where the older frame ends at the right edge, and takes the container's next size once its own shows.
- (void)resizeWithOldSuperviewSize:(NSSize)oldSize {
  BOOL filled = NSEqualSizes(self.frame.size, oldSize);
  if (!_shownWidth && (!filled || ![self keepsRightEdge])) {
    [super resizeWithOldSuperviewSize:oldSize];
    return;
  }
  [self standAtRightEdge];
}

- (BOOL)keepsRightEdge {
  return [[self.superview.layer valueForKey:@"openArcTrailingContents"] boolValue];
}

- (void)cutsAtOwnWidth:(BOOL)cuts {
  for (CALayer* layer in self.layer.sublayers) {
    layer.masksToBounds = cuts;
  }
}

- (void)standAtRightEdge {
  NSRect bounds = self.superview.bounds;
  if (![self keepsRightEdge] || NSHeight(bounds) != NSHeight(self.frame) || !self.window ||
      self.hiddenOrHasHiddenAncestor || ![self respondsToSelector:@selector(_doAfterNextPresentationUpdate:)]) {
    _shownWidth = 0;
    [self cutsAtOwnWidth:YES];
    self.frame = bounds;
    return;
  }
  if (!_shownWidth && NSWidth(bounds) != NSWidth(self.frame)) {
    _shownWidth = NSWidth(self.frame);
    NSUInteger wait = ++_wait;
    __weak OpenArcShellWebKitWebView* weakSelf = self;
    void (^shown)(void) = ^{
      [weakSelf sizeShown:wait];
    };
    // A wider older frame reaches past the view's new width; the container cuts it at its own edges.
    [self cutsAtOwnWidth:NO];
    self.frame = NSMakeRect(NSMaxX(bounds) - _shownWidth, NSMinY(bounds), NSWidth(bounds), NSHeight(bounds));
    [(NSObject*)self _doAfterNextPresentationUpdate:shown];
    // A page that does not answer takes the container's size anyway.
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 250 * NSEC_PER_MSEC), dispatch_get_main_queue(), shown);
    return;
  }
  CGFloat width = _shownWidth ?: NSWidth(self.frame);
  [self setFrameOrigin:NSMakePoint(NSMaxX(bounds) - width, NSMinY(bounds))];
}

- (void)sizeShown:(NSUInteger)wait {
  if (!_shownWidth || _wait != wait) {
    return;
  }
  _shownWidth = 0;
  [self cutsAtOwnWidth:YES];
  if (self.superview) {
    [self standAtRightEdge];
  }
}

- (NSUndoManager*)undoManager {
  // Text edits in the page undo on their own: WebKit registers an edit outside any group, which a window's manager
  // that never groups by event refuses with an exception.
  if (!self.pageUndoManager) {
    self.pageUndoManager = [[NSUndoManager alloc] init];
  }
  return self.pageUndoManager;
}

- (BOOL)becomeFirstResponder {
  BOOL accepted = [super becomeFirstResponder];
  OpenArcShellWebKitPage* page = self.page;
  if (@available(macOS 15.4, *)) {
    if (accepted && page && !page.closed) {
      [(OpenArcShellExtensionHost*)page.extensionHost focusPage:page];
    }
  }
  if (accepted && page && !page.closed && g_callbacks.page_focused) {
    g_callbacks.page_focused(g_callbacks.context, page.pageID);
  }
  return accepted;
}

@end

static OpenArcShellWebKitPage* Page(oa_page_id page) {
  return g_pages[@(page)];
}

static WKWebView* View(oa_page_id page) {
  OpenArcShellWebKitPage* found = Page(page);
  return found.closed ? nil : found.webView;
}

static void WithdrawPrompts(OpenArcShellWebKitPage* page) {
  for (NSNumber* prompt in page.prompts.allObjects) {
    void (^decision)(int) = g_prompt_decisions[prompt];
    [g_prompt_decisions removeObjectForKey:prompt];
    [g_prompt_pages removeObjectForKey:prompt];
    if (decision) {
      decision(-1);
    }
    if (g_callbacks.permission_withdrawn) {
      g_callbacks.permission_withdrawn(g_callbacks.context, page.pageID, prompt.unsignedLongLongValue);
    }
  }
  [page.prompts removeAllObjects];
}

@implementation OpenArcShellWebKitPage

- (instancetype)initWithConfiguration:(WKWebViewConfiguration*)configuration pageID:(oa_page_id)pageID {
  self = [super init];
  if (!self) {
    return nil;
  }
  _pageID = pageID;
  _prompts = [NSMutableSet set];
  _frameScripts = [NSMutableArray array];
  _appearanceFrames = [NSMutableArray array];
  _mediaToken = [@"__openArcMedia" stringByAppendingString:[NSUUID.UUID.UUIDString
                                                              stringByReplacingOccurrencesOfString:@"-"
                                                                                        withString:@""]];
  // A popup's configuration carries its opener's controller: this page gets its own, for its scripts and lists.
  configuration.userContentController = [[WKUserContentController alloc] init];
  configuration.applicationNameForUserAgent = SafariApplicationName();
  OpenArcShellWebKitMessageProxy* proxy = [[OpenArcShellWebKitMessageProxy alloc] init];
  proxy.page = self;
  [configuration.userContentController addScriptMessageHandler:proxy contentWorld:AppearanceWorld()
                                                        name:@"openArcAdaptiveDarkMode"];
  [configuration.userContentController addScriptMessageHandler:proxy name:kMediaMessage];
  [configuration.userContentController addScriptMessageHandler:proxy name:kPrintMessage];
  _webView = [[OpenArcShellWebKitWebView alloc] initWithFrame:NSZeroRect configuration:configuration];
  _webView.page = self;
  _webView.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
  _webView.allowsBackForwardNavigationGestures = YES;
  _webView.allowsMagnification = YES;
  if (@available(macOS 13.3, *)) {
    _webView.inspectable = YES;
  }
  _webView.UIDelegate = self;
  _webView.navigationDelegate = self;
  for (NSString* key in ObservedKeys()) {
    [_webView addObserver:self forKeyPath:key options:0 context:NULL];
  }
  [self installScriptsForURLString:nil];
  return self;
}

- (BOOL)isEphemeral {
  return !self.webView.configuration.websiteDataStore.isPersistent;
}

/// The layer's own scripts, then the shell's for the main frame's next document at `urlString` (a site's Boost, the
/// userscripts), then those its frames asked for; and the blocker's lists for the site. Private pages run only the
/// layer's, as the Mac app's run no Boosts there.
- (void)installScriptsForURLString:(NSString*)urlString {
  WKUserContentController* controller = self.webView.configuration.userContentController;
  [controller removeAllUserScripts];
  [self.frameScripts removeAllObjects];
  NSUserDefaults* defaults = NSUserDefaults.standardUserDefaults;
  if ([defaults boolForKey:@"browser.adaptiveDarkMode.enabled"] && AppearanceScript()) {
    NSAppearance* appearance = self.webView.effectiveAppearance;
    BOOL dark = [[appearance bestMatchFromAppearancesWithNames:@[ NSAppearanceNameAqua, NSAppearanceNameDarkAqua ]]
        isEqualToString:NSAppearanceNameDarkAqua];
    NSArray* excluded = [defaults stringArrayForKey:@"browser.adaptiveDarkMode.excludedHosts"] ?: @[];
    NSString* config = JSONText(@{@"enabled": @YES, @"dark": @(dark), @"excludedHosts": excluded});
    NSString* script = [NSString stringWithFormat:@"%@\n;\nwindow.__openArcAdaptiveDarkMode.boot(%@);",
                                                  AppearanceScript(), config];
    [controller addUserScript:[[WKUserScript alloc] initWithSource:script
                                                     injectionTime:WKUserScriptInjectionTimeAtDocumentStart
                                                  forMainFrameOnly:NO
                                                    inContentWorld:AppearanceWorld()]];
  }
  for (NSString* source in @[ MediaObserverScript(self.mediaToken), PrintScript() ]) {
    [controller addUserScript:[[WKUserScript alloc] initWithSource:source
                                                     injectionTime:WKUserScriptInjectionTimeAtDocumentStart
                                                  forMainFrameOnly:NO]];
  }
  if (urlString.length > 0 && g_callbacks.document_scripts) {
    NSMutableArray<NSString*>* scripts = [NSMutableArray array];
    g_callbacks.document_scripts(g_callbacks.context, self.pageID, Text(urlString), Text(urlString), true, AddText,
                                 (__bridge void*)scripts);
    for (NSString* source in scripts) {
      [controller addUserScript:[[WKUserScript alloc] initWithSource:source
                                                       injectionTime:WKUserScriptInjectionTimeAtDocumentStart
                                                    forMainFrameOnly:YES]];
    }
  }
  [controller removeAllContentRuleLists];
  if (urlString.length > 0 && g_callbacks.content_rule_lists) {
    NSMutableArray<NSString*>* names = [NSMutableArray array];
    g_callbacks.content_rule_lists(g_callbacks.context, self.pageID, Text(urlString), AddText,
                                   (__bridge void*)names);
    for (NSString* name in names) {
      WKContentRuleList* list = g_rule_lists[name];
      if (list) {
        [controller addContentRuleList:list];
      }
    }
  }
}

/// A frame's next document at `urlString` runs the shell's scripts for frames, only in a frame at that address.
- (void)addScriptsForFrameURLString:(NSString*)urlString documentURLString:(NSString*)documentURLString {
  if (!g_callbacks.document_scripts || urlString.length == 0) {
    return;
  }
  NSMutableArray<NSString*>* scripts = [NSMutableArray array];
  g_callbacks.document_scripts(g_callbacks.context, self.pageID, Text(urlString), Text(documentURLString), false,
                               AddText, (__bridge void*)scripts);
  NSString* address = JSONLiteral(urlString);
  for (NSString* source in scripts) {
    NSString* guarded =
        [NSString stringWithFormat:@"if (window.top !== window && location.href === %@) {\n%@\n}", address, source];
    WKUserScript* script = [[WKUserScript alloc] initWithSource:guarded
                                                  injectionTime:WKUserScriptInjectionTimeAtDocumentStart
                                               forMainFrameOnly:NO];
    [self.frameScripts addObject:script];
    [self.webView.configuration.userContentController addUserScript:script];
  }
}

- (void)observeValueForKeyPath:(NSString*)keyPath
                      ofObject:(id)object
                        change:(NSDictionary<NSKeyValueChangeKey, id>*)change
                       context:(void*)context {
  WKWebView* webView = self.webView;
  if (self.closed) {
    return;
  }
  if (@available(macOS 15.4, *)) {
    WKWebExtensionTabChangedProperties changed = [keyPath isEqualToString:@"title"] ? WKWebExtensionTabChangedPropertiesTitle
                                                 : [keyPath isEqualToString:@"URL"] ? WKWebExtensionTabChangedPropertiesURL
                                                 : [keyPath isEqualToString:@"loading"]
                                                     ? WKWebExtensionTabChangedPropertiesLoading
                                                     : WKWebExtensionTabChangedPropertiesNone;
    if (changed != WKWebExtensionTabChangedPropertiesNone) {
      [(OpenArcShellExtensionHost*)self.extensionHost page:self changed:changed];
    }
  }
  if ([keyPath isEqualToString:@"title"]) {
    if (g_callbacks.title_changed) {
      g_callbacks.title_changed(g_callbacks.context, self.pageID, Text(webView.title));
    }
  } else if ([keyPath isEqualToString:@"URL"]) {
    if (g_callbacks.address_changed && webView.URL) {
      g_callbacks.address_changed(g_callbacks.context, self.pageID, Text(webView.URL.absoluteString));
    }
  } else if ([keyPath isEqualToString:@"cameraCaptureState"] || [keyPath isEqualToString:@"microphoneCaptureState"]) {
    if (g_callbacks.capture_changed) {
      g_callbacks.capture_changed(g_callbacks.context, self.pageID,
                                  webView.cameraCaptureState == WKMediaCaptureStateActive,
                                  webView.microphoneCaptureState == WKMediaCaptureStateActive);
    }
  } else if (([keyPath isEqualToString:@"loading"] || [keyPath isEqualToString:@"canGoBack"] ||
              [keyPath isEqualToString:@"canGoForward"]) && g_callbacks.loading_changed) {
    g_callbacks.loading_changed(g_callbacks.context, self.pageID, webView.isLoading, webView.canGoBack,
                                webView.canGoForward);
  }
  if (g_callbacks.security_changed && ([keyPath isEqualToString:@"URL"] || [keyPath isEqualToString:@"loading"] ||
                                       [keyPath isEqualToString:@"hasOnlySecureContent"] ||
                                       [keyPath isEqualToString:@"serverTrust"])) {
    // As BrowserWebKitPage.securityLevel: serverTrust belongs to the committed page, never to a pending address.
    NSString* scheme = webView.URL.scheme.lowercaseString;
    int level = 0;
    if ([scheme isEqualToString:@"https"] && !webView.isLoading && webView.serverTrust) {
      level = webView.hasOnlySecureContent ? 3 : 6;
    } else if ([scheme isEqualToString:@"http"]) {
      level = 6;
    }
    g_callbacks.security_changed(g_callbacks.context, self.pageID, Text(webView.URL.absoluteString), level);
  }
}

- (void)close {
  if (self.closed) {
    return;
  }
  self.closed = YES;
  WithdrawPrompts(self);
  if (@available(macOS 15.4, *)) {
    [(OpenArcShellExtensionHost*)self.extensionHost unregisterPage:self];
  }
  WKWebView* webView = self.webView;
  for (NSString* key in ObservedKeys()) {
    [webView removeObserver:self forKeyPath:key];
  }
  [webView stopLoading];
  [webView pauseAllMediaPlaybackWithCompletionHandler:nil];
  [webView.configuration.userContentController removeAllScriptMessageHandlers];
  webView.navigationDelegate = nil;
  webView.UIDelegate = nil;
  if ([webView respondsToSelector:@selector(_setFindDelegate:)]) {
    [(id)webView _setFindDelegate:nil];
  }
  [webView removeFromSuperview];
  [webView loadHTMLString:@"" baseURL:nil];
}

/// Fetches the source of the page `view-source:<address>` names and shows it as text at that address.
- (void)showSourceOfURL:(NSURL*)url {
  NSString* address = url.absoluteString;
  NSURL* inner = [NSURL URLWithString:[address substringFromIndex:@"view-source:".length]];
  NSString* innerScheme = inner.scheme.lowercaseString;
  if (!inner || !([innerScheme isEqualToString:@"http"] || [innerScheme isEqualToString:@"https"])) {
    return;
  }
  __weak OpenArcShellWebKitPage* weakSelf = self;
  [[NSURLSession.sharedSession
        dataTaskWithURL:inner
      completionHandler:^(NSData* data, NSURLResponse* response, NSError* error) {
        NSString* text = data ? ([[NSString alloc] initWithData:data encoding:NSUTF8StringEncoding]
                                     ?: [[NSString alloc] initWithData:data encoding:NSISOLatin1StringEncoding])
                              : error.localizedDescription;
        NSMutableString* escaped = [(text ?: @"") mutableCopy];
        [escaped replaceOccurrencesOfString:@"&" withString:@"&amp;" options:0 range:NSMakeRange(0, escaped.length)];
        [escaped replaceOccurrencesOfString:@"<" withString:@"&lt;" options:0 range:NSMakeRange(0, escaped.length)];
        [escaped replaceOccurrencesOfString:@">" withString:@"&gt;" options:0 range:NSMakeRange(0, escaped.length)];
        NSMutableString* title = [address mutableCopy];
        [title replaceOccurrencesOfString:@"<" withString:@"&lt;" options:0 range:NSMakeRange(0, title.length)];
        NSString* html = [NSString
            stringWithFormat:@"<!doctype html><meta charset=\"utf-8\"><title>%@</title><meta name=\"color-scheme\" "
                              "content=\"light dark\"><pre style=\"white-space: pre-wrap; word-break: break-all; "
                              "font: 12px ui-monospace, monospace; margin: 8px\">%@</pre>",
                             title, escaped];
        dispatch_async(dispatch_get_main_queue(), ^{
          OpenArcShellWebKitPage* page = weakSelf;
          if (!page || page.closed) {
            return;
          }
          page.sourceAddress = address;
          [page.webView loadSimulatedRequest:[NSURLRequest requestWithURL:url] responseHTMLString:html];
        });
      }] resume];
}

- (void)reportFavicon {
  NSString* script = @"(() => { const link = [...document.querySelectorAll('link[rel~=\"icon\" i]')].pop();\n"
                     "return link ? link.href : new URL('/favicon.ico', location.href).href; })()";
  __weak OpenArcShellWebKitPage* weakSelf = self;
  [self.webView evaluateJavaScript:script
                 completionHandler:^(id value, NSError* error) {
                   OpenArcShellWebKitPage* page = weakSelf;
                   NSString* url = ValueText(value);
                   if (page && !page.closed && url.length && g_callbacks.favicon_changed) {
                     g_callbacks.favicon_changed(g_callbacks.context, page.pageID, Text(url));
                   }
                 }];
}

/// The shell owns site decisions. Even a previous grant needs the requesting page's profile and
/// system consent. A prompt closed or withdrawn unanswered gets -1.
- (void)askForKinds:(NSArray<NSString*>*)kinds origin:(NSString*)origin decision:(void (^)(int))decision {
  if (!g_callbacks.permission_requested) {
    decision(-1);
    return;
  }
  if (!g_prompt_decisions) {
    g_prompt_decisions = [NSMutableDictionary dictionary];
    g_prompt_pages = [NSMutableDictionary dictionary];
  }
  const uint64_t prompt = kPromptTag | g_next_prompt++;
  g_prompt_decisions[@(prompt)] = [decision copy];
  g_prompt_pages[@(prompt)] = @(self.pageID);
  [self.prompts addObject:@(prompt)];
  g_callbacks.permission_requested(g_callbacks.context, self.pageID, prompt, Text(origin),
                                   Text([kinds componentsJoinedByString:@","]));
}

#pragma mark WKNavigationDelegate

- (void)webView:(WKWebView*)webView
    decidePolicyForNavigationAction:(WKNavigationAction*)action
                    decisionHandler:(void (^)(WKNavigationActionPolicy))decisionHandler {
  NSURL* url = action.request.URL;
  if (!url) {
    decisionHandler(WKNavigationActionPolicyCancel);
    return;
  }
  NSString* scheme = url.scheme.lowercaseString ?: @"";
  const BOOL mainFrame = action.targetFrame == nil || action.targetFrame.isMainFrame;
  if ([scheme isEqualToString:@"openarc"] && [url.host.lowercaseString isEqualToString:@"share"]) {
    if (mainFrame && action.sourceFrame.isMainFrame && !self.isEphemeral &&
        action.navigationType == WKNavigationTypeLinkActivated && g_callbacks.app_link) {
      g_callbacks.app_link(self.pageID, Text(url.absoluteString));
    }
    decisionHandler(WKNavigationActionPolicyCancel);
    return;
  }
  // View Source: WebKit has no source page of its own, so the layer shows the page's source text itself.
  if ([scheme isEqualToString:@"view-source"]) {
    if ([url.absoluteString isEqualToString:self.sourceAddress]) {
      decisionHandler(WKNavigationActionPolicyAllow);
      return;
    }
    decisionHandler(WKNavigationActionPolicyCancel);
    if (mainFrame) {
      [self showSourceOfURL:url];
    }
    return;
  }
  if (![@[ @"http", @"https", @"about", @"blob", @"data", @"file", @"javascript", @"openarc", @"chrome" ]
          containsObject:scheme]) {
    // Another app's link, such as mailto: or an app's own scheme.
    if ((action.navigationType == WKNavigationTypeLinkActivated || mainFrame) &&
        !(g_callbacks.app_link && g_callbacks.app_link(self.pageID, Text(url.absoluteString)))) {
      [NSWorkspace.sharedWorkspace openURL:url];
    }
    decisionHandler(WKNavigationActionPolicyCancel);
    return;
  }
  // A Command- or middle click opens a tab; the first load of a window the page opened (a context menu's Open Link in
  // New Window carries its click) stays in that window.
  if (action.navigationType == WKNavigationTypeLinkActivated && mainFrame && webView.backForwardList.currentItem) {
    const NSEventModifierFlags flags = action.modifierFlags;
    if ((flags & NSEventModifierFlagCommand) || action.buttonNumber == 2) {
      if (g_callbacks.open_requested) {
        g_callbacks.open_requested(g_callbacks.context, self.pageID, Text(url.absoluteString),
                                   (flags & NSEventModifierFlagShift) != 0);
      }
      decisionHandler(WKNavigationActionPolicyCancel);
      return;
    }
    // A pinned tab's link to another site opens in Peek when Settings say so, the tab keeping its page.
    if (g_peeks_link && g_peeks_link(g_peeks_link_context, self.pageID, Text(webView.URL.absoluteString ?: @""),
                                     Text(url.absoluteString))) {
      decisionHandler(WKNavigationActionPolicyCancel);
      return;
    }
  }
  if (action.shouldPerformDownload) {
    decisionHandler(WKNavigationActionPolicyDownload);
    return;
  }
  if (mainFrame) {
    [self installScriptsForURLString:url.absoluteString];
  } else if ([scheme isEqualToString:@"http"] || [scheme isEqualToString:@"https"]) {
    [self addScriptsForFrameURLString:url.absoluteString documentURLString:webView.URL.absoluteString ?: @""];
  }
  decisionHandler(WKNavigationActionPolicyAllow);
}

- (void)webView:(WKWebView*)webView
    decidePolicyForNavigationResponse:(WKNavigationResponse*)response
                      decisionHandler:(void (^)(WKNavigationResponsePolicy))decisionHandler {
  decisionHandler(response.canShowMIMEType || !response.forMainFrame ? WKNavigationResponsePolicyAllow
                                                                     : WKNavigationResponsePolicyDownload);
}

- (void)webView:(WKWebView*)webView navigationAction:(WKNavigationAction*)action didBecomeDownload:(WKDownload*)download {
  [OpenArcShellWebKitDownloads.shared start:download page:self];
}

- (void)webView:(WKWebView*)webView
    navigationResponse:(WKNavigationResponse*)response
     didBecomeDownload:(WKDownload*)download {
  [OpenArcShellWebKitDownloads.shared start:download page:self];
}

- (void)webView:(WKWebView*)webView didCommitNavigation:(WKNavigation*)navigation {
  // A new document: the old one's prompts go, as Chrome withdraws them.
  WithdrawPrompts(self);
}

- (void)webView:(WKWebView*)webView didFinishNavigation:(WKNavigation*)navigation {
  [self reportFavicon];
}

- (void)webViewWebContentProcessDidTerminate:(WKWebView*)webView {
  if (!self.closed) {
    [webView reload];
  }
}

#pragma mark WKUIDelegate

// A link or script asking for a new window gets a page of its own with WebKit's configuration, so the opener keeps
// `window.opener` (sign-in windows need it); the shell gives it a tab.
- (WKWebView*)webView:(WKWebView*)webView
    createWebViewWithConfiguration:(WKWebViewConfiguration*)configuration
               forNavigationAction:(WKNavigationAction*)action
                    windowFeatures:(WKWindowFeatures*)windowFeatures {
  const oa_page_id opened = g_next_page++;
  OpenArcShellWebKitPage* page = [[OpenArcShellWebKitPage alloc] initWithConfiguration:configuration pageID:opened];
  page.downloadProfile = self.downloadProfile;
  page.privateDownloads = self.privateDownloads;
  g_pages[@(opened)] = page;
  page.webView.hidden = YES;
  // WebKit's copy of the opener's configuration carries its extension controller: the new page is the host's tab too.
  if (@available(macOS 15.4, *)) {
    page.extensionHost = self.extensionHost;
    [(OpenArcShellExtensionHost*)page.extensionHost registerPage:page];
  }
  const NSEventModifierFlags flags = action.modifierFlags;
  const BOOL background = (flags & NSEventModifierFlagCommand) && !(flags & NSEventModifierFlagShift);
  if (g_callbacks.page_opened) {
    g_callbacks.page_opened(g_callbacks.context, self.pageID, opened, Text(action.request.URL.absoluteString ?: @""),
                            !background);
  }
  return page.webView;
}

- (void)webViewDidClose:(WKWebView*)webView {
  oa_webkit_page_close(self.pageID);
}

- (void)presentDialog:(NSString*)message
                frame:(WKFrameInfo*)frame
              buttons:(NSArray<NSString*>*)buttons
                field:(NSString*)field
           completion:(void (^)(NSModalResponse response, NSString* text))completion {
  NSAlert* alert = [[NSAlert alloc] init];
  NSString* host = frame.securityOrigin.host;
  alert.messageText = host.length ? host : g_dialog_title;
  alert.informativeText = message ?: @"";
  for (NSString* title in buttons) {
    [alert addButtonWithTitle:title];
  }
  NSTextField* input = nil;
  if (field) {
    input = [NSTextField textFieldWithString:field];
    input.frame = NSMakeRect(0, 0, 260, 24);
    alert.accessoryView = input;
  }
  NSWindow* window = self.webView.window;
  if (!window) {
    completion([alert runModal], input.stringValue ?: @"");
    return;
  }
  [alert beginSheetModalForWindow:window
                completionHandler:^(NSModalResponse response) {
                  completion(response, input.stringValue ?: @"");
                }];
}

- (void)webView:(WKWebView*)webView
    runJavaScriptAlertPanelWithMessage:(NSString*)message
                      initiatedByFrame:(WKFrameInfo*)frame
                     completionHandler:(void (^)(void))completionHandler {
  [self presentDialog:message
                frame:frame
              buttons:@[ g_dialog_ok ]
                field:nil
           completion:^(NSModalResponse response, NSString* text) {
             completionHandler();
           }];
}

- (void)webView:(WKWebView*)webView
    runJavaScriptConfirmPanelWithMessage:(NSString*)message
                        initiatedByFrame:(WKFrameInfo*)frame
                       completionHandler:(void (^)(BOOL))completionHandler {
  [self presentDialog:message
                frame:frame
              buttons:@[ g_dialog_ok, g_dialog_cancel ]
                field:nil
           completion:^(NSModalResponse response, NSString* text) {
             completionHandler(response == NSAlertFirstButtonReturn);
           }];
}

- (void)webView:(WKWebView*)webView
    runJavaScriptTextInputPanelWithPrompt:(NSString*)prompt
                              defaultText:(NSString*)defaultText
                         initiatedByFrame:(WKFrameInfo*)frame
                        completionHandler:(void (^)(NSString*))completionHandler {
  [self presentDialog:prompt
                frame:frame
              buttons:@[ g_dialog_ok, g_dialog_cancel ]
                field:defaultText ?: @""
           completion:^(NSModalResponse response, NSString* text) {
             completionHandler(response == NSAlertFirstButtonReturn ? text : nil);
           }];
}

- (void)webView:(WKWebView*)webView
    runOpenPanelWithParameters:(WKOpenPanelParameters*)parameters
              initiatedByFrame:(WKFrameInfo*)frame
             completionHandler:(void (^)(NSArray<NSURL*>*))completionHandler {
  NSOpenPanel* panel = [NSOpenPanel openPanel];
  panel.allowsMultipleSelection = parameters.allowsMultipleSelection;
  panel.canChooseDirectories = parameters.allowsDirectories;
  panel.canChooseFiles = YES;
  NSWindow* window = webView.window;
  if (!window) {
    completionHandler([panel runModal] == NSModalResponseOK ? panel.URLs : nil);
    return;
  }
  [panel beginSheetModalForWindow:window
                completionHandler:^(NSModalResponse response) {
                  completionHandler(response == NSModalResponseOK ? panel.URLs : nil);
                }];
}

// The camera and the microphone: the shell's own prompt asks, once macOS let the app use them.
- (void)webView:(WKWebView*)webView
    requestMediaCapturePermissionForOrigin:(WKSecurityOrigin*)origin
                          initiatedByFrame:(WKFrameInfo*)frame
                                      type:(WKMediaCaptureType)type
                           decisionHandler:(void (^)(WKPermissionDecision))decisionHandler
    API_AVAILABLE(macos(12.0)) {
  // The permission belongs to the requesting frame. Do not apply a top-level grant to a
  // different or opaque frame. The shell checks the top-level page independently.
  if (!frame.securityOrigin.host.length || ![OriginText(frame.securityOrigin) isEqualToString:OriginText(origin)]) {
    decisionHandler(WKPermissionDecisionDeny);
    return;
  }
  NSArray<NSString*>* kinds = type == WKMediaCaptureTypeCamera       ? @[ @"camera" ]
                              : type == WKMediaCaptureTypeMicrophone ? @[ @"microphone" ]
                                                                     : @[ @"camera", @"microphone" ];
  [self askForKinds:kinds
             origin:OriginText(origin)
           decision:^(int answer) {
             decisionHandler(answer == 1 ? WKPermissionDecisionGrant : WKPermissionDecisionDeny);
           }];
}

// The page's location: WebKit asks the app before macOS does.
- (void)_webView:(WKWebView*)webView
    requestGeolocationPermissionForOrigin:(WKSecurityOrigin*)origin
                         initiatedByFrame:(WKFrameInfo*)frame
                          decisionHandler:(void (^)(WKPermissionDecision))decisionHandler {
  [self askForKinds:@[ @"location" ]
             origin:OriginText(origin)
           decision:^(int answer) {
             decisionHandler(answer == 1 ? WKPermissionDecisionGrant : WKPermissionDecisionDeny);
           }];
}

- (void)_webView:(WKWebView*)webView
    requestGeolocationPermissionForFrame:(WKFrameInfo*)frame
                         decisionHandler:(void (^)(BOOL))decisionHandler {
  [self askForKinds:@[ @"location" ]
             origin:OriginText(frame.securityOrigin)
           decision:^(int answer) {
             decisionHandler(answer == 1);
           }];
}

// The link under the pointer, for the status and 5-Second Previews.
- (void)_webView:(WKWebView*)webView
    mouseDidMoveOverElement:(id)hitTestResult
                  withFlags:(NSEventModifierFlags)flags
                   userInfo:(id)userInfo {
  NSURL* link = [hitTestResult respondsToSelector:@selector(absoluteLinkURL)] ? [hitTestResult absoluteLinkURL] : nil;
  if (g_callbacks.status_changed) {
    g_callbacks.status_changed(g_callbacks.context, self.pageID, Text(link.absoluteString ?: @""));
  }
}

#pragma mark Find

/// The find sent first for `string`, taken out with those before it.
- (NSDictionary*)takePendingFindFor:(NSString*)string {
  NSUInteger index = [self.pendingFinds indexOfObjectPassingTest:^BOOL(NSDictionary* find, NSUInteger i, BOOL* stop) {
    return [find[@"text"] isEqualToString:string];
  }];
  if (index == NSNotFound) {
    return nil;
  }
  NSDictionary* find = self.pendingFinds[index];
  [self.pendingFinds removeObjectsInRange:NSMakeRange(0, index + 1)];
  return find;
}

/// `_WKFindDelegate`: the matches of `_findString:options:maxCount:`. The index WebKit reports is a counter it
/// moves by one per find and resets only when nothing matches or its find UI hides, not when the query changes, so
/// it drifts from the selected match as a query is typed. The page counts the steps itself (`oa_webkit_page_find`).
- (void)_webView:(WKWebView*)webView
    didFindMatches:(NSUInteger)matches
         forString:(NSString*)string
    withMatchIndex:(NSInteger)matchIndex {
  NSDictionary* find = [self takePendingFindFor:string];
  if (!find) {
    return;
  }
  const NSInteger count = (NSInteger)MIN(matches, kFindMaxCount);
  const BOOL forward = [find[@"forward"] boolValue];
  const NSInteger previous = self.findOrdinal;
  NSInteger ordinal = 0;
  if (count > 0) {
    if (![find[@"steps"] boolValue]) {
      ordinal = forward ? 1 : count;
    } else if (forward) {
      ordinal = previous >= 1 && previous < count ? previous + 1 : 1;
    } else {
      ordinal = previous > 1 && previous <= count ? previous - 1 : count;
    }
  }
  self.findOrdinal = ordinal;
  // The match stays, for the next step to select it again, unless a later query took the place. One this
  // document's selection does not show as text (another frame, a shadow tree, a field) keeps no range.
  NSString* keep = [NSString
      stringWithFormat:@"(() => { const kept = window.__openArcFindMatch; if (kept && kept.session > %ld) return;"
                        " const selection = getSelection(); const range = selection.rangeCount ?"
                        " selection.getRangeAt(0) : null; const text = range && !range.collapsed &&"
                        " range.startContainer.nodeType === Node.TEXT_NODE && range.endContainer.nodeType ==="
                        " Node.TEXT_NODE; window.__openArcFindMatch = { session: %ld, range: text ?"
                        " range.cloneRange() : null }; })()",
                       (long)[find[@"session"] integerValue], (long)[find[@"session"] integerValue]];
  [webView evaluateJavaScript:keep inFrame:nil inContentWorld:FindWorld() completionHandler:nil];
  if (g_callbacks.find_result) {
    // Past the most WebKit counts, a step can land on a match the bar does not count.
    g_callbacks.find_result(g_callbacks.context, self.pageID, count, matches > kFindMaxCount ? 0 : ordinal);
  }
}

- (void)_webView:(WKWebView*)webView didFailToFindString:(NSString*)string {
  NSDictionary* find = [self takePendingFindFor:string];
  if (!find) {
    return;
  }
  // WebKit clears the selection when nothing matches, so the next find of this query starts over.
  if (self.findSession == [find[@"session"] integerValue]) {
    self.findText = nil;
  }
  self.findOrdinal = 0;
  if (g_callbacks.find_result) {
    g_callbacks.find_result(g_callbacks.context, self.pageID, 0, 0);
  }
}

@end

#pragma mark - Downloads

@interface OpenArcShellWebKitTrackedDownload : NSObject
@property(nonatomic, copy) NSString* profile;
@property(nonatomic) BOOL privateDownloads;
@property(nonatomic) uint32_t identifier;
@property(nonatomic) oa_page_id page;
@property(nonatomic, copy) NSString* urlString;
@property(nonatomic, copy) NSString* fileName;
@property(nonatomic, copy) NSString* path;
@property(nonatomic) int64_t lastBytes;
@property(nonatomic, strong) NSDate* lastReport;
@property(nonatomic) int64_t speed;
@end

@implementation OpenArcShellWebKitTrackedDownload
@end

@implementation OpenArcShellWebKitDownloads {
  NSMapTable<WKDownload*, OpenArcShellWebKitTrackedDownload*>* _downloads;
  NSMutableDictionary<NSNumber*, WKDownload*>* _byID;
  uint32_t _nextID;
}

+ (instancetype)shared {
  static OpenArcShellWebKitDownloads* shared;
  if (!shared) {
    shared = [[OpenArcShellWebKitDownloads alloc] init];
  }
  return shared;
}

- (instancetype)init {
  self = [super init];
  if (self) {
    _downloads = [NSMapTable strongToStrongObjectsMapTable];
    _byID = [NSMutableDictionary dictionary];
  }
  return self;
}

- (void)start:(WKDownload*)download page:(OpenArcShellWebKitPage*)page {
  OpenArcShellWebKitTrackedDownload* tracked = [[OpenArcShellWebKitTrackedDownload alloc] init];
  tracked.identifier = kDownloadTag | ++_nextID;
  tracked.page = page.pageID;
  tracked.profile = page.downloadProfile;
  tracked.privateDownloads = page.privateDownloads;
  tracked.urlString = download.originalRequest.URL.absoluteString ?: @"";
  tracked.fileName = @"";
  tracked.path = @"";
  tracked.lastReport = [NSDate date];
  [_downloads setObject:tracked forKey:download];
  _byID[@(tracked.identifier)] = download;
  download.delegate = self;
  [download.progress addObserver:self forKeyPath:@"completedUnitCount" options:0 context:(__bridge void*)download];
}

- (void)observeValueForKeyPath:(NSString*)keyPath
                      ofObject:(id)object
                        change:(NSDictionary<NSKeyValueChangeKey, id>*)change
                       context:(void*)context {
  WKDownload* download = (__bridge WKDownload*)context;
  dispatch_async(dispatch_get_main_queue(), ^{
    [self report:download state:0];
  });
}

- (void)cancel:(uint32_t)identifier {
  WKDownload* download = _byID[@(identifier)];
  if (!download) {
    return;
  }
  [download cancel:^(NSData* resumeData){
  }];
  [self report:download state:2];
  [self forget:download];
}

- (void)download:(WKDownload*)download
    decideDestinationUsingResponse:(NSURLResponse*)response
                 suggestedFilename:(NSString*)suggestedFilename
                 completionHandler:(void (^)(NSURL*))completionHandler {
  OpenArcShellWebKitTrackedDownload* tracked = [_downloads objectForKey:download];
  if (!tracked) {
    completionHandler(nil);
    return;
  }
  NSString* folder = DownloadDirectory(tracked.profile);
  NSString* name = suggestedFilename.length ? suggestedFilename : @"download";
  NSString* base = name.stringByDeletingPathExtension;
  NSString* extension = name.pathExtension;
  NSString* candidate = [folder stringByAppendingPathComponent:name];
  for (NSInteger index = 1; [NSFileManager.defaultManager fileExistsAtPath:candidate]; index++) {
    NSString* numbered = extension.length ? [NSString stringWithFormat:@"%@ (%ld).%@", base, (long)index, extension]
                                          : [NSString stringWithFormat:@"%@ (%ld)", base, (long)index];
    candidate = [folder stringByAppendingPathComponent:numbered];
  }
  tracked.path = candidate;
  tracked.fileName = candidate.lastPathComponent;
  completionHandler([NSURL fileURLWithPath:candidate]);
  [self report:download state:0];
}

- (void)downloadDidFinish:(WKDownload*)download {
  [self report:download state:1];
  [self forget:download];
}

- (void)download:(WKDownload*)download didFailWithError:(NSError*)error resumeData:(NSData*)resumeData {
  [self report:download state:3];
  [self forget:download];
}

/// 0 in progress, 1 complete, 2 cancelled, 3 interrupted, as the Chrome layer numbers them.
- (void)report:(WKDownload*)download state:(int)state {
  OpenArcShellWebKitTrackedDownload* tracked = [_downloads objectForKey:download];
  if (!tracked || !g_callbacks.download_updated) {
    return;
  }
  const int64_t received = download.progress.completedUnitCount;
  const int64_t total = download.progress.totalUnitCount;
  NSDate* now = [NSDate date];
  const NSTimeInterval elapsed = [now timeIntervalSinceDate:tracked.lastReport];
  if (elapsed >= 0.5) {
    tracked.speed = (int64_t)((double)MAX(0, received - tracked.lastBytes) / elapsed);
    tracked.lastBytes = received;
    tracked.lastReport = now;
  } else if (state == 0 && received != total && received != 0) {
    // KVO fires for every chunk; the list needs a few updates a second.
    return;
  }
  g_callbacks.download_updated(g_callbacks.context, tracked.page, tracked.identifier, Text(tracked.fileName),
                               Text(tracked.urlString), Text(tracked.path), received, MAX(total, 0),
                               state == 0 ? tracked.speed : 0, state,
                               tracked.privateDownloads ? NULL : tracked.profile.UTF8String);
}

- (void)forget:(WKDownload*)download {
  OpenArcShellWebKitTrackedDownload* tracked = [_downloads objectForKey:download];
  if (!tracked) {
    return;
  }
  [download.progress removeObserver:self forKeyPath:@"completedUnitCount" context:(__bridge void*)download];
  [_byID removeObjectForKey:@(tracked.identifier)];
  [_downloads removeObjectForKey:download];
}

@end

#pragma mark - Input

/// DevTools' input methods for the agent CLI, as `BrowserPeerPageInput` sends them: clicks, keys and text arrive as
/// AppKit events in the page's view, so the page takes them as the person's own. Points are CSS pixels.
static NSDictionary<NSString*, NSNumber*>* KeyCodes(void) {
  return @{
    @"Enter" : @36,  @"Tab" : @48,       @"Escape" : @53,     @"Backspace" : @51,  @"Delete" : @117,
    @"Space" : @49,  @"ArrowUp" : @126,  @"ArrowDown" : @125, @"ArrowLeft" : @123, @"ArrowRight" : @124,
    @"Home" : @115,  @"End" : @119,      @"PageUp" : @116,    @"PageDown" : @121,  @"KeyA" : @0,
    @"KeyS" : @1,    @"KeyD" : @2,       @"KeyF" : @3,        @"KeyH" : @4,        @"KeyG" : @5,
    @"KeyZ" : @6,    @"KeyX" : @7,       @"KeyC" : @8,        @"KeyV" : @9,        @"KeyB" : @11,
    @"KeyQ" : @12,   @"KeyW" : @13,      @"KeyE" : @14,       @"KeyR" : @15,       @"KeyY" : @16,
    @"KeyT" : @17,   @"Digit1" : @18,    @"Digit2" : @19,     @"Digit3" : @20,     @"Digit4" : @21,
    @"Digit6" : @22, @"Digit5" : @23,    @"Digit9" : @25,     @"Digit7" : @26,     @"Digit8" : @28,
    @"Digit0" : @29, @"KeyO" : @31,      @"KeyU" : @32,       @"KeyI" : @34,       @"KeyP" : @35,
    @"KeyL" : @37,   @"KeyJ" : @38,      @"KeyK" : @40,       @"KeyN" : @45,       @"KeyM" : @46,
  };
}

static NSDictionary<NSString*, NSNumber*>* FunctionKeys(void) {
  return @{
    @"Tab" : @0x09,
    @"Escape" : @0x1B,
    @"Backspace" : @0x7F,
    @"Delete" : @(NSDeleteFunctionKey),
    @"ArrowUp" : @(NSUpArrowFunctionKey),
    @"ArrowDown" : @(NSDownArrowFunctionKey),
    @"ArrowLeft" : @(NSLeftArrowFunctionKey),
    @"ArrowRight" : @(NSRightArrowFunctionKey),
    @"Home" : @(NSHomeFunctionKey),
    @"End" : @(NSEndFunctionKey),
    @"PageUp" : @(NSPageUpFunctionKey),
    @"PageDown" : @(NSPageDownFunctionKey),
  };
}

static NSEventModifierFlags Modifiers(NSDictionary* params) {
  const NSInteger bits = [params[@"modifiers"] integerValue];
  NSEventModifierFlags flags = 0;
  if (bits & 1) flags |= NSEventModifierFlagOption;
  if (bits & 2) flags |= NSEventModifierFlagControl;
  if (bits & 4) flags |= NSEventModifierFlagCommand;
  if (bits & 8) flags |= NSEventModifierFlagShift;
  return flags;
}

static NSView* KeyTarget(WKWebView* view) {
  NSResponder* responder = view.window.firstResponder;
  if ([responder isKindOfClass:NSView.class] && [(NSView*)responder isDescendantOf:view]) {
    return (NSView*)responder;
  }
  return view;
}

static void FocusView(WKWebView* view) {
  NSResponder* responder = view.window.firstResponder;
  if (![responder isKindOfClass:NSView.class] || ![(NSView*)responder isDescendantOf:view]) {
    [view.window makeFirstResponder:view];
  }
}

static void InsertText(WKWebView* view, NSString* text) {
  FocusView(view);
  id target = KeyTarget(view);
  if ([target conformsToProtocol:@protocol(NSTextInputClient)]) {
    [(id<NSTextInputClient>)target insertText:text ?: @"" replacementRange:NSMakeRange(NSNotFound, 0)];
  }
}

static void DispatchKey(WKWebView* view, NSDictionary* params) {
  NSString* type = params[@"type"] ?: @"";
  NSString* code = params[@"code"] ?: @"";
  if ([type isEqualToString:@"char"]) {
    InsertText(view, params[@"text"]);
    return;
  }
  NSString* characters = [params[@"text"] length] ? params[@"text"] : nil;
  if (!characters && FunctionKeys()[code]) {
    unichar character = (unichar)FunctionKeys()[code].unsignedShortValue;
    characters = [NSString stringWithCharacters:&character length:1];
  }
  if (!characters && [params[@"key"] length] == 1) {
    characters = params[@"key"];
  }
  NSEvent* event = [NSEvent keyEventWithType:[type isEqualToString:@"keyUp"] ? NSEventTypeKeyUp : NSEventTypeKeyDown
                                    location:NSZeroPoint
                               modifierFlags:Modifiers(params)
                                   timestamp:NSProcessInfo.processInfo.systemUptime
                                windowNumber:view.window.windowNumber
                                     context:nil
                                  characters:characters ?: @""
                 charactersIgnoringModifiers:characters ?: @""
                                   isARepeat:NO
                                     keyCode:KeyCodes()[code].unsignedShortValue];
  if (!event) {
    return;
  }
  FocusView(view);
  NSView* responder = KeyTarget(view);
  if ([type isEqualToString:@"keyUp"]) {
    [responder keyUp:event];
  } else {
    [responder keyDown:event];
  }
}

static void DispatchMouse(WKWebView* view, NSDictionary* params, CGSize viewport) {
  const double x = [params[@"x"] doubleValue];
  const double y = [params[@"y"] doubleValue];
  NSString* type = params[@"type"] ?: @"";
  if ([type isEqualToString:@"mouseWheel"]) {
    // AppKit makes no wheel event for a window; the scroller under the point scrolls as a wheel would. The body of a
    // page whose root element clips nothing gives its overflow to the viewport and scrolls nothing itself.
    NSString* script = [NSString
        stringWithFormat:@"(() => { let e = document.elementFromPoint(%f, %f);\n"
                          "const viewport = (n) => n === document.body && getComputedStyle(document.documentElement).overflowY === 'visible';\n"
                          "while (e && (viewport(e) || !(e.scrollHeight > e.clientHeight && /(auto|scroll)/.test(getComputedStyle(e).overflowY)))) {\n"
                          "e = e.parentElement; }\n"
                          "(e || document.scrollingElement || document.documentElement).scrollBy(%f, %f); })()",
                         x, y, [params[@"deltaX"] doubleValue], [params[@"deltaY"] doubleValue]];
    [view evaluateJavaScript:script completionHandler:nil];
    return;
  }
  const NSRect bounds = view.bounds;
  const double localY = y * bounds.size.height / viewport.height;
  const NSPoint local = NSMakePoint(x * bounds.size.width / viewport.width,
                                    view.isFlipped ? localY : bounds.size.height - localY);
  const NSPoint location = [view convertPoint:local toView:nil];
  NSString* button = params[@"button"] ?: @"left";
  NSEventType kind;
  if ([type isEqualToString:@"mouseMoved"]) {
    // A move with the left button held is a drag.
    kind = [button isEqualToString:@"left"] && [params[@"buttons"] integerValue] == 1 ? NSEventTypeLeftMouseDragged
                                                                                      : NSEventTypeMouseMoved;
  } else if ([type isEqualToString:@"mousePressed"]) {
    kind = [button isEqualToString:@"right"]    ? NSEventTypeRightMouseDown
           : [button isEqualToString:@"middle"] ? NSEventTypeOtherMouseDown
                                                : NSEventTypeLeftMouseDown;
  } else if ([type isEqualToString:@"mouseReleased"]) {
    kind = [button isEqualToString:@"right"]    ? NSEventTypeRightMouseUp
           : [button isEqualToString:@"middle"] ? NSEventTypeOtherMouseUp
                                                : NSEventTypeLeftMouseUp;
  } else {
    return;
  }
  const BOOL down = kind == NSEventTypeLeftMouseDown || kind == NSEventTypeRightMouseDown ||
                    kind == NSEventTypeOtherMouseDown;
  NSEvent* event = [NSEvent mouseEventWithType:kind
                                      location:location
                                 modifierFlags:Modifiers(params)
                                     timestamp:NSProcessInfo.processInfo.systemUptime
                                  windowNumber:view.window.windowNumber
                                       context:nil
                                   eventNumber:0
                                    clickCount:params[@"clickCount"] ? [params[@"clickCount"] integerValue]
                                                                     : (kind == NSEventTypeMouseMoved ? 0 : 1)
                                      pressure:down ? 1 : 0];
  switch (kind) {
    case NSEventTypeMouseMoved:
      [view mouseMoved:event];
      break;
    case NSEventTypeLeftMouseDragged:
      [view mouseDragged:event];
      break;
    case NSEventTypeLeftMouseDown:
      [view mouseDown:event];
      break;
    case NSEventTypeLeftMouseUp:
      [view mouseUp:event];
      break;
    case NSEventTypeRightMouseDown:
      [view rightMouseDown:event];
      break;
    case NSEventTypeRightMouseUp:
      [view rightMouseUp:event];
      break;
    case NSEventTypeOtherMouseDown:
      [view otherMouseDown:event];
      break;
    default:
      [view otherMouseUp:event];
      break;
  }
}

#pragma mark - Extensions

static NSMutableDictionary<NSString*, OpenArcShellExtensionHost*>* g_extension_hosts API_AVAILABLE(macos(15.4));

static NSError* ExtensionUnsupported(void) {
  return [NSError errorWithDomain:@"OpenArcExtensions"
                             code:1
                         userInfo:@{NSLocalizedDescriptionKey : @"WebKit pages do not support this yet."}];
}

API_AVAILABLE(macos(15.4))
@interface OpenArcShellExtensionWindow : NSObject <WKWebExtensionWindow>
@property(nonatomic, weak) OpenArcShellExtensionHost* host;
@property(nonatomic) BOOL privateWindow;
@end

/// One WebKit page, as extensions see a tab.
API_AVAILABLE(macos(15.4))
@interface OpenArcShellExtensionTab : NSObject <WKWebExtensionTab>
@property(nonatomic, weak) OpenArcShellExtensionHost* host;
@property(nonatomic) oa_page_id pageID;
@property(nonatomic) BOOL privatePage;
@end

API_AVAILABLE(macos(15.4))
@interface OpenArcShellExtensionHost ()
@property(nonatomic, strong) OpenArcShellExtensionWindow* normalWindow;
@property(nonatomic, strong) OpenArcShellExtensionWindow* privateWindow;
/// The profile's pages, in the order they opened.
@property(nonatomic, strong) NSMutableArray<OpenArcShellExtensionTab*>* tabs;
@property(nonatomic) oa_page_id focusedPage;
/// Loaded contexts and the folders they came from, by ID.
@property(nonatomic, strong) NSMutableDictionary<NSString*, WKWebExtensionContext*>* contexts;
@property(nonatomic, strong) NSMutableDictionary<NSString*, NSString*>* loadedFolders;
/// What the shell wants running, by ID.
@property(nonatomic, strong) NSDictionary<NSString*, NSDictionary*>* wanted;
@property(nonatomic, strong) NSMutableSet<NSString*>* loading;
- (OpenArcShellExtensionTab*)tabForPageID:(oa_page_id)pageID;
- (OpenArcShellExtensionTab*)activeTabPrivate:(BOOL)isPrivate;
- (NSArray<OpenArcShellExtensionTab*>*)tabsPrivate:(BOOL)isPrivate;
- (OpenArcShellExtensionWindow*)windowPrivate:(BOOL)isPrivate;
@end

@implementation OpenArcShellExtensionHost

- (instancetype)initWithProfileKey:(NSString*)profileKey {
  self = [super init];
  if (!self) {
    return nil;
  }
  // The Mac app's identifier for the profile's controller, so both interfaces keep one extension storage.
  NSUUID* identifier = StoreIdentifier([@"extensions." stringByAppendingString:profileKey]);
  _controller = [[WKWebExtensionController alloc]
      initWithConfiguration:[WKWebExtensionControllerConfiguration configurationWithIdentifier:identifier]];
  _controller.delegate = self;
  _tabs = [NSMutableArray array];
  _contexts = [NSMutableDictionary dictionary];
  _loadedFolders = [NSMutableDictionary dictionary];
  _loading = [NSMutableSet set];
  _wanted = @{};
  _normalWindow = [[OpenArcShellExtensionWindow alloc] init];
  _normalWindow.host = self;
  _privateWindow = [[OpenArcShellExtensionWindow alloc] init];
  _privateWindow.host = self;
  _privateWindow.privateWindow = YES;
  [_controller didOpenWindow:_normalWindow];
  [_controller didOpenWindow:_privateWindow];
  return self;
}

#pragma mark Extensions

/// Loads, unloads and updates the contexts to match `entries` (the shell's JSON: `id`, `name`, `directory`,
/// `baseHost`, `allowsPrivate`, `grantedPermissions`, `sites`, `grantedMatchPatterns`).
- (void)setEntries:(NSArray<NSDictionary*>*)entries {
  NSMutableDictionary<NSString*, NSDictionary*>* wanted = [NSMutableDictionary dictionary];
  for (NSDictionary* entry in entries) {
    if ([entry isKindOfClass:NSDictionary.class] && [entry[@"id"] isKindOfClass:NSString.class] &&
        [entry[@"directory"] isKindOfClass:NSString.class]) {
      wanted[entry[@"id"]] = entry;
    }
  }
  self.wanted = wanted;
  for (NSString* identifier in self.contexts.allKeys) {
    NSDictionary* entry = wanted[identifier];
    if (!entry || ![entry[@"directory"] isEqualToString:self.loadedFolders[identifier]]) {
      [self unload:identifier];
    }
  }
  for (NSString* identifier in wanted) {
    WKWebExtensionContext* context = self.contexts[identifier];
    if (context) {
      [self apply:wanted[identifier] to:context];
    } else {
      [self load:wanted[identifier]];
    }
  }
}

- (void)load:(NSDictionary*)entry {
  NSString* identifier = entry[@"id"];
  NSString* folder = entry[@"directory"];
  NSString* loadingKey = [NSString stringWithFormat:@"%@\t%@", identifier, folder];
  if ([self.loading containsObject:loadingKey]) {
    return;
  }
  [self.loading addObject:loadingKey];
  __weak OpenArcShellExtensionHost* weakSelf = self;
  [WKWebExtension
      extensionWithResourceBaseURL:[NSURL fileURLWithPath:folder isDirectory:YES]
                 completionHandler:^(WKWebExtension* extension, NSError* error) {
                   dispatch_async(dispatch_get_main_queue(), ^{
                     OpenArcShellExtensionHost* host = weakSelf;
                     [host.loading removeObject:loadingKey];
                     [host finishLoading:identifier folder:folder extension:extension error:error];
                   });
                 }];
}

- (void)finishLoading:(NSString*)identifier
               folder:(NSString*)folder
            extension:(WKWebExtension*)extension
                error:(NSError*)error {
  // The shell may have changed its mind while WebKit read the files.
  NSDictionary* entry = self.wanted[identifier];
  if (!entry || ![entry[@"directory"] isEqualToString:folder] || self.contexts[identifier]) {
    return;
  }
  if (!extension) {
    NSLog(@"OpenArc: WebKit pages skip %@: %@", identifier, error.localizedDescription);
    return;
  }
  WKWebExtensionContext* context = [WKWebExtensionContext contextForExtension:extension];
  context.uniqueIdentifier = identifier;
  NSURL* baseURL = [NSURL URLWithString:[NSString stringWithFormat:@"webkit-extension://%@/", entry[@"baseHost"]]];
  if (baseURL) {
    context.baseURL = baseURL;
  }
  context.inspectionName = [entry[@"name"] isKindOfClass:NSString.class] ? entry[@"name"] : identifier;
  [self apply:entry to:context];
  NSError* loadError = nil;
  if (![self.controller loadExtensionContext:context error:&loadError]) {
    NSLog(@"OpenArc: WebKit pages skip %@: %@", identifier, loadError.localizedDescription);
    return;
  }
  self.contexts[identifier] = context;
  self.loadedFolders[identifier] = folder;
  for (NSError* problem in extension.errors) {
    NSLog(@"OpenArc: %@: %@", context.inspectionName, problem.localizedDescription);
  }
}

- (void)unload:(NSString*)identifier {
  WKWebExtensionContext* context = self.contexts[identifier];
  [self.contexts removeObjectForKey:identifier];
  [self.loadedFolders removeObjectForKey:identifier];
  if (context) {
    [self.controller unloadExtensionContext:context error:nil];
  }
}

/// Private access and the grants, as the Mac app's `applyPermissions` sets them.
- (void)apply:(NSDictionary*)entry to:(WKWebExtensionContext*)context {
  context.hasAccessToPrivateData = [entry[@"allowsPrivate"] boolValue];
  NSDate* forever = NSDate.distantFuture;
  NSMutableDictionary<WKWebExtensionPermission, NSDate*>* permissions = [NSMutableDictionary dictionary];
  for (NSString* name in [entry[@"grantedPermissions"] isKindOfClass:NSArray.class] ? entry[@"grantedPermissions"] : @[]) {
    if ([name isKindOfClass:NSString.class]) {
      permissions[name] = forever;
    }
  }
  context.grantedPermissions = permissions;
  NSMutableDictionary<WKWebExtensionMatchPattern*, NSDate*>* patterns = [NSMutableDictionary dictionary];
  void (^grant)(NSString*) = ^(NSString* string) {
    WKWebExtensionMatchPattern* pattern = [string isKindOfClass:NSString.class]
                                              ? [[WKWebExtensionMatchPattern alloc] initWithString:string error:nil]
                                              : nil;
    if (pattern) {
      patterns[pattern] = forever;
    }
  };
  if ([entry[@"sites"] isKindOfClass:NSArray.class]) {
    for (NSString* host in entry[@"sites"]) {
      if ([host isKindOfClass:NSString.class]) {
        grant([NSString stringWithFormat:@"*://%@/*", host]);
        grant([NSString stringWithFormat:@"*://*.%@/*", host]);
      }
    }
  } else {
    for (WKWebExtensionMatchPattern* pattern in context.webExtension.allRequestedMatchPatterns) {
      patterns[pattern] = forever;
    }
  }
  for (NSString* string in [entry[@"grantedMatchPatterns"] isKindOfClass:NSArray.class] ? entry[@"grantedMatchPatterns"]
                                                                                       : @[]) {
    grant(string);
  }
  context.grantedPermissionMatchPatterns = patterns;
}

/// Clears what an extension kept in WebKit's storage, once it is gone.
- (void)removeDataOf:(NSString*)identifier {
  WKWebExtensionController* controller = self.controller;
  NSSet<WKWebExtensionDataType>* types = WKWebExtensionController.allExtensionDataTypes;
  [controller fetchDataRecordsOfTypes:types
                    completionHandler:^(NSArray<WKWebExtensionDataRecord*>* records) {
                      NSPredicate* mine = [NSPredicate predicateWithBlock:^BOOL(WKWebExtensionDataRecord* record,
                                                                                NSDictionary* bindings) {
                        return [record.uniqueIdentifier isEqualToString:identifier];
                      }];
                      NSArray* matching = [records filteredArrayUsingPredicate:mine];
                      if (matching.count > 0) {
                        [controller removeDataOfTypes:types fromDataRecords:matching completionHandler:^{
                        }];
                      }
                    }];
}

#pragma mark Pages

- (void)registerPage:(OpenArcShellWebKitPage*)page {
  if (!page || [self tabForPageID:page.pageID]) {
    return;
  }
  OpenArcShellExtensionTab* tab = [[OpenArcShellExtensionTab alloc] init];
  tab.host = self;
  tab.pageID = page.pageID;
  tab.privatePage = page.isEphemeral;
  [self.tabs addObject:tab];
  [self.controller didOpenTab:tab];
}

- (void)unregisterPage:(OpenArcShellWebKitPage*)page {
  OpenArcShellExtensionTab* tab = [self tabForPageID:page.pageID];
  if (!tab) {
    return;
  }
  [self.tabs removeObject:tab];
  if (self.focusedPage == page.pageID) {
    self.focusedPage = 0;
  }
  [self.controller didCloseTab:tab windowIsClosing:NO];
}

- (void)focusPage:(OpenArcShellWebKitPage*)page {
  OpenArcShellExtensionTab* tab = [self tabForPageID:page.pageID];
  if (!tab || self.focusedPage == page.pageID) {
    return;
  }
  OpenArcShellExtensionTab* previous = [self tabForPageID:self.focusedPage];
  self.focusedPage = page.pageID;
  [self.controller didActivateTab:tab previousActiveTab:previous];
  [self.controller didFocusWindow:[self windowPrivate:tab.privatePage]];
}

- (void)page:(OpenArcShellWebKitPage*)page changed:(WKWebExtensionTabChangedProperties)properties {
  OpenArcShellExtensionTab* tab = [self tabForPageID:page.pageID];
  if (tab) {
    [self.controller didChangeTabProperties:properties forTab:tab];
  }
}

- (OpenArcShellExtensionTab*)tabForPageID:(oa_page_id)pageID {
  for (OpenArcShellExtensionTab* tab in self.tabs) {
    if (tab.pageID == pageID) {
      return tab;
    }
  }
  return nil;
}

- (NSArray<OpenArcShellExtensionTab*>*)tabsPrivate:(BOOL)isPrivate {
  return [self.tabs filteredArrayUsingPredicate:[NSPredicate predicateWithBlock:^BOOL(OpenArcShellExtensionTab* tab,
                                                                                     NSDictionary* bindings) {
                      return tab.privatePage == isPrivate;
                    }]];
}

- (OpenArcShellExtensionTab*)activeTabPrivate:(BOOL)isPrivate {
  OpenArcShellExtensionTab* focused = [self tabForPageID:self.focusedPage];
  if (focused && focused.privatePage == isPrivate) {
    return focused;
  }
  return [self tabsPrivate:isPrivate].lastObject;
}

- (OpenArcShellExtensionWindow*)windowPrivate:(BOOL)isPrivate {
  return isPrivate ? self.privateWindow : self.normalWindow;
}

#pragma mark WKWebExtensionControllerDelegate

- (NSArray<id<WKWebExtensionWindow>>*)webExtensionController:(WKWebExtensionController*)controller
                              openWindowsForExtensionContext:(WKWebExtensionContext*)context {
  return context.hasAccessToPrivateData ? @[ self.normalWindow, self.privateWindow ] : @[ self.normalWindow ];
}

- (id<WKWebExtensionWindow>)webExtensionController:(WKWebExtensionController*)controller
                  focusedWindowForExtensionContext:(WKWebExtensionContext*)context {
  const BOOL isPrivate = [self tabForPageID:self.focusedPage].privatePage;
  return isPrivate && !context.hasAccessToPrivateData ? nil : [self windowPrivate:isPrivate];
}

// A new tab opens through the page that is showing; it stays a web page.
- (void)webExtensionController:(WKWebExtensionController*)controller
    openNewTabUsingConfiguration:(WKWebExtensionTabConfiguration*)configuration
             forExtensionContext:(WKWebExtensionContext*)context
               completionHandler:(void (^)(id<WKWebExtensionTab>, NSError*))completionHandler {
  NSURL* url = configuration.url;
  NSString* scheme = url.scheme.lowercaseString;
  OpenArcShellExtensionTab* from = [self tabForPageID:self.focusedPage] ?: self.tabs.lastObject;
  if (!url || !([scheme isEqualToString:@"http"] || [scheme isEqualToString:@"https"]) || !from ||
      !g_callbacks.open_requested) {
    completionHandler(nil, ExtensionUnsupported());
    return;
  }
  g_callbacks.open_requested(g_callbacks.context, from.pageID, Text(url.absoluteString), configuration.shouldBeActive);
  completionHandler(nil, nil);
}

// Chromium's prompt granted what the extension has; WebKit pages add nothing.
- (void)webExtensionController:(WKWebExtensionController*)controller
          promptForPermissions:(NSSet<WKWebExtensionPermission>*)permissions
                         inTab:(id<WKWebExtensionTab>)tab
           forExtensionContext:(WKWebExtensionContext*)context
             completionHandler:(void (^)(NSSet<WKWebExtensionPermission>*, NSDate*))completionHandler {
  completionHandler([NSSet set], nil);
}

- (void)webExtensionController:(WKWebExtensionController*)controller
    promptForPermissionMatchPatterns:(NSSet<WKWebExtensionMatchPattern*>*)matchPatterns
                               inTab:(id<WKWebExtensionTab>)tab
                 forExtensionContext:(WKWebExtensionContext*)context
                   completionHandler:(void (^)(NSSet<WKWebExtensionMatchPattern*>*, NSDate*))completionHandler {
  completionHandler([NSSet set], nil);
}

@end

@implementation OpenArcShellExtensionWindow

- (NSArray<id<WKWebExtensionTab>>*)tabsForWebExtensionContext:(WKWebExtensionContext*)context {
  return [self.host tabsPrivate:self.privateWindow] ?: @[];
}

- (id<WKWebExtensionTab>)activeTabForWebExtensionContext:(WKWebExtensionContext*)context {
  return [self.host activeTabPrivate:self.privateWindow];
}

- (WKWebExtensionWindowType)windowTypeForWebExtensionContext:(WKWebExtensionContext*)context {
  return WKWebExtensionWindowTypeNormal;
}

- (WKWebExtensionWindowState)windowStateForWebExtensionContext:(WKWebExtensionContext*)context {
  return WKWebExtensionWindowStateNormal;
}

- (BOOL)isPrivateForWebExtensionContext:(WKWebExtensionContext*)context {
  return self.privateWindow;
}

- (CGRect)frameForWebExtensionContext:(WKWebExtensionContext*)context {
  return View([self.host activeTabPrivate:self.privateWindow].pageID).window.frame;
}

- (CGRect)screenFrameForWebExtensionContext:(WKWebExtensionContext*)context {
  return View([self.host activeTabPrivate:self.privateWindow].pageID).window.screen.frame;
}

@end

@implementation OpenArcShellExtensionTab

- (id<WKWebExtensionWindow>)windowForWebExtensionContext:(WKWebExtensionContext*)context {
  return View(self.pageID) ? [self.host windowPrivate:self.privatePage] : nil;
}

- (NSUInteger)indexInWindowForWebExtensionContext:(WKWebExtensionContext*)context {
  const NSUInteger index = [[self.host tabsPrivate:self.privatePage] indexOfObject:self];
  return index == NSNotFound ? 0 : index;
}

- (WKWebView*)webViewForWebExtensionContext:(WKWebExtensionContext*)context {
  return View(self.pageID);
}

- (NSString*)titleForWebExtensionContext:(WKWebExtensionContext*)context {
  return View(self.pageID).title;
}

- (NSURL*)urlForWebExtensionContext:(WKWebExtensionContext*)context {
  return View(self.pageID).URL;
}

- (BOOL)isLoadingCompleteForWebExtensionContext:(WKWebExtensionContext*)context {
  return !View(self.pageID).isLoading;
}

- (BOOL)isSelectedForWebExtensionContext:(WKWebExtensionContext*)context {
  return [self.host activeTabPrivate:self.privatePage] == self;
}

- (void)loadURL:(NSURL*)url
    forWebExtensionContext:(WKWebExtensionContext*)context
         completionHandler:(void (^)(NSError*))completionHandler {
  oa_webkit_page_load(self.pageID, Text(url.absoluteString));
  completionHandler(nil);
}

- (void)reloadFromOrigin:(BOOL)fromOrigin
    forWebExtensionContext:(WKWebExtensionContext*)context
         completionHandler:(void (^)(NSError*))completionHandler {
  oa_webkit_page_command(self.pageID, fromOrigin ? 4 : 2);
  completionHandler(nil);
}

- (void)goBackForWebExtensionContext:(WKWebExtensionContext*)context
                   completionHandler:(void (^)(NSError*))completionHandler {
  oa_webkit_page_command(self.pageID, 0);
  completionHandler(nil);
}

- (void)goForwardForWebExtensionContext:(WKWebExtensionContext*)context
                      completionHandler:(void (^)(NSError*))completionHandler {
  oa_webkit_page_command(self.pageID, 1);
  completionHandler(nil);
}

// As a page closing itself: the shell closes its tab.
- (void)closeForWebExtensionContext:(WKWebExtensionContext*)context
                  completionHandler:(void (^)(NSError*))completionHandler {
  oa_webkit_page_close(self.pageID);
  completionHandler(nil);
}

- (void)takeSnapshotUsingConfiguration:(WKSnapshotConfiguration*)configuration
                forWebExtensionContext:(WKWebExtensionContext*)context
                     completionHandler:(void (^)(NSImage*, NSError*))completionHandler {
  WKWebView* webView = View(self.pageID);
  if (!webView) {
    completionHandler(nil, nil);
    return;
  }
  [webView takeSnapshotWithConfiguration:configuration completionHandler:completionHandler];
}

- (BOOL)shouldGrantPermissionsOnUserGestureForWebExtensionContext:(WKWebExtensionContext*)context {
  return YES;
}

@end

/// The profile's host, made on first use; nil for an empty key.
static id ExtensionHost(NSString* profileKey) {
  if (@available(macOS 15.4, *)) {
    if (profileKey.length == 0) {
      return nil;
    }
    if (!g_extension_hosts) {
      g_extension_hosts = [NSMutableDictionary dictionary];
    }
    OpenArcShellExtensionHost* host = g_extension_hosts[profileKey];
    if (!host) {
      host = [[OpenArcShellExtensionHost alloc] initWithProfileKey:profileKey];
      g_extension_hosts[profileKey] = host;
    }
    return host;
  }
  return nil;
}

/// The extensions the profile at `profile_key` runs in its pages, as JSON (the core's `page_extensions_json`):
/// new ones load, gone or moved ones unload, and the rest take their grants and private access anew.
void oa_webkit_set_extensions(const char* profile_key, const char* json) {
  if (@available(macOS 15.4, *)) {
    NSData* data = [String(json) dataUsingEncoding:NSUTF8StringEncoding];
    id entries = data ? [NSJSONSerialization JSONObjectWithData:data options:0 error:nil] : nil;
    [(OpenArcShellExtensionHost*)ExtensionHost(String(profile_key))
        setEntries:[entries isKindOfClass:NSArray.class] ? entries : @[]];
  }
}

/// Clears the WebKit storage of an extension the profile at `profile_key` no longer has.
void oa_webkit_remove_extension_data(const char* profile_key, const char* identifier) {
  if (@available(macOS 15.4, *)) {
    [(OpenArcShellExtensionHost*)ExtensionHost(String(profile_key)) removeDataOf:String(identifier)];
  }
}

/// Reads an unpacked extension as WebKit does; `done` gets NULL when it can run, else why not, on the main thread.
void oa_webkit_check_extension(const char* directory, void (*done)(void* context, const char* error), void* context) {
  if (@available(macOS 15.4, *)) {
    [WKWebExtension extensionWithResourceBaseURL:[NSURL fileURLWithPath:String(directory) isDirectory:YES]
                               completionHandler:^(WKWebExtension* extension, NSError* error) {
                                 dispatch_async(dispatch_get_main_queue(), ^{
                                   done(context, extension ? NULL
                                                           : Text(error.localizedDescription ?: @"unreadable"));
                                 });
                               }];
    return;
  }
  done(context, "WebKit extensions need macOS 15.4");
}

#pragma mark - The shell's calls

void oa_webkit_set_callbacks(const oa_webkit_callbacks* callbacks) {
  g_callbacks = *callbacks;
  if (!g_pages) {
    g_pages = [NSMutableDictionary dictionary];
  }
}

/// The words of a page's alerts: the accept and dismiss buttons and the title of one from a page without a host.
void oa_webkit_set_dialog_strings(const char* ok, const char* cancel, const char* title) {
  g_dialog_ok = String(ok);
  g_dialog_cancel = String(cancel);
  g_dialog_title = String(title);
}

/// A page in `container`; `extensionsKey` names the profile whose extensions it runs (none when empty).
static OpenArcShellWebKitPage* MakePage(NSView* container, const char* url, bool hidden, WKWebsiteDataStore* store,
                                        NSString* extensionsKey) {
  if (!container) {
    return nil;
  }
  if (!g_pages) {
    g_pages = [NSMutableDictionary dictionary];
  }
  const oa_page_id pageID = g_next_page++;
  WKWebViewConfiguration* configuration = NewConfiguration(store);
  id host = nil;
  if (@available(macOS 15.4, *)) {
    host = ExtensionHost(extensionsKey);
    configuration.webExtensionController = [(OpenArcShellExtensionHost*)host controller];
  }
  OpenArcShellWebKitPage* page = [[OpenArcShellWebKitPage alloc] initWithConfiguration:configuration pageID:pageID];
  page.downloadProfile = extensionsKey;
  // On macOS 13 even regular secondary profiles can use nonpersistent WebKit stores.
  page.privateDownloads = store == g_ephemeral_store;
  if (@available(macOS 15.4, *)) {
    page.extensionHost = host;
    [(OpenArcShellExtensionHost*)host registerPage:page];
  }
  WKWebView* webView = page.webView;
  webView.frame = container.bounds;
  webView.hidden = hidden;
  [container addSubview:webView];
  g_pages[@(pageID)] = page;
  NSString* address = String(url);
  NSURL* target = address.length ? [NSURL URLWithString:address] : nil;
  if (target.isFileURL) {
    [webView loadFileURL:target allowingReadAccessToURL:target.URLByDeletingLastPathComponent];
  } else if (target) {
    [webView loadRequest:[NSURLRequest requestWithURL:target]];
  }
  // Reported once the shell's call returned, as CEF reports a page it made.
  dispatch_async(dispatch_get_main_queue(), ^{
    if (g_pages[@(pageID)] && g_callbacks.page_created) {
      g_callbacks.page_created(g_callbacks.context, pageID);
    }
  });
  return page;
}

/// A page in the profile whose data folder is `profile_key` (the Mac app's store for it), or the app's default store
/// for an empty key.
oa_page_id oa_webkit_page_create(void* parent, const char* url, bool hidden, const char* profile_key) {
  return MakePage((__bridge NSView*)parent, url, hidden, DataStore(String(profile_key)), String(profile_key)).pageID;
}

/// A page that keeps no website data, for a private window; every private page shares one store while the app runs,
/// as the Mac app's do. It runs the extensions of the profile at `extensions_key` that are allowed in private
/// browsing.
oa_page_id oa_webkit_page_create_ephemeral(void* parent, const char* url, bool hidden, const char* extensions_key) {
  if (!g_ephemeral_store) {
    g_ephemeral_store = [WKWebsiteDataStore nonPersistentDataStore];
  }
  return MakePage((__bridge NSView*)parent, url, hidden, g_ephemeral_store, String(extensions_key)).pageID;
}

/// Puts a page WebKit opened (`page_opened`) into the shell's container.
bool oa_webkit_page_attach(oa_page_id page, void* parent) {
  WKWebView* webView = View(page);
  NSView* container = (__bridge NSView*)parent;
  if (!webView || !container) {
    return false;
  }
  webView.frame = container.bounds;
  [container addSubview:webView];
  dispatch_async(dispatch_get_main_queue(), ^{
    if (g_pages[@(page)] && g_callbacks.page_created) {
      g_callbacks.page_created(g_callbacks.context, page);
    }
  });
  return true;
}

void oa_webkit_page_load(oa_page_id page, const char* url) {
  NSURL* target = [NSURL URLWithString:String(url)];
  WKWebView* webView = View(page);
  if (target.isFileURL) {
    [webView loadFileURL:target allowingReadAccessToURL:target.URLByDeletingLastPathComponent];
  } else if (target) {
    [webView loadRequest:[NSURLRequest requestWithURL:target]];
  }
}

/// 0 back, 1 forward, 2 reload, 3 stop, 4 reload past the cache.
void oa_webkit_page_command(oa_page_id page, int command) {
  WKWebView* webView = View(page);
  switch (command) {
    case 0:
      [webView goBack];
      break;
    case 1:
      [webView goForward];
      break;
    case 2:
      [webView reload];
      break;
    case 3:
      [webView stopLoading];
      break;
    case 4:
      [webView reloadFromOrigin];
      break;
  }
}

void oa_webkit_page_set_hidden(oa_page_id page, bool hidden) {
  View(page).hidden = hidden;
}

void oa_webkit_page_set_focus(oa_page_id page, bool focus) {
  WKWebView* webView = View(page);
  if (focus && webView.window) {
    [webView.window makeFirstResponder:webView];
  }
}

void oa_webkit_page_close(oa_page_id page) {
  OpenArcShellWebKitPage* found = Page(page);
  if (!found) {
    return;
  }
  [found close];
  [g_pages removeObjectForKey:@(page)];
  dispatch_async(dispatch_get_main_queue(), ^{
    if (g_callbacks.page_closed) {
      g_callbacks.page_closed(g_callbacks.context, page);
    }
  });
}

/// Finds `text`, forward or back, ignoring case. WebKit's private find also counts the matches and says which one is
/// selected; the public call only says whether one was found.
void oa_webkit_page_find(oa_page_id page, const char* text, bool forward) {
  OpenArcShellWebKitPage* found = Page(page);
  WKWebView* webView = View(page);
  NSString* string = String(text);
  if (!webView || string.length == 0) {
    return;
  }
  if ([webView respondsToSelector:@selector(_findString:options:maxCount:)] &&
      [webView respondsToSelector:@selector(_setFindDelegate:)]) {
    [(id)webView _setFindDelegate:found];
    // A new query starts from no selection, so WebKit selects the first match (the last going back); a step first
    // selects the match the previous find selected again.
    const BOOL starts = ![found.findText isEqualToString:string];
    if (starts) {
      found.findSession += 1;
      found.findText = string;
    }
    if (!found.pendingFinds) {
      found.pendingFinds = [NSMutableArray array];
    }
    const NSInteger session = found.findSession;
    const NSInteger generation = found.findGeneration;
    NSString* select = [NSString
        stringWithFormat:@"(() => { const kept = window.__openArcFindMatch, selection = getSelection();"
                          " if (!%@ && kept && kept.session === %ld) { if (!kept.range) return true;"
                          " if (kept.range.startContainer.isConnected && !kept.range.collapsed) {"
                          " selection.removeAllRanges(); selection.addRange(kept.range); return true; } }"
                          " window.__openArcFindMatch = { session: %ld, range: null };"
                          " selection.removeAllRanges(); return false; })()",
                         starts ? @"true" : @"false", (long)session, (long)session];
    __weak OpenArcShellWebKitPage* weak = found;
    // Every find waits for its script, so finds reach WebKit in the order they were asked for.
    [webView evaluateJavaScript:select
                        inFrame:nil
                 inContentWorld:FindWorld()
              completionHandler:^(id value, NSError* error) {
                OpenArcShellWebKitPage* page = weak;
                if (!page || page.closed || generation != page.findGeneration) {
                  return;
                }
                // The script answers whether the previous match is selected again; without an answer a step
                // trusts the selection WebKit left.
                const BOOL steps = [value isKindOfClass:NSNumber.class] ? [value boolValue] : !starts;
                [page.pendingFinds addObject:@{@"text" : string, @"steps" : @(steps), @"forward" : @(forward),
                                               @"session" : @(session)}];
                NSUInteger options = kFindWrapAround | kFindDetermineMatchIndex | kFindCaseInsensitive;
                if (!forward) {
                  options |= kFindBackwards;
                }
                [(id)page.webView _findString:string options:options maxCount:kFindMaxCount];
              }];
    return;
  }
  WKFindConfiguration* configuration = [[WKFindConfiguration alloc] init];
  configuration.backwards = !forward;
  configuration.caseSensitive = NO;
  configuration.wraps = YES;
  [webView findString:string
      withConfiguration:configuration
      completionHandler:^(WKFindResult* result) {
        if (g_callbacks.find_result) {
          g_callbacks.find_result(g_callbacks.context, page, result.matchFound ? 1 : 0, result.matchFound ? 1 : 0);
        }
      }];
}

void oa_webkit_page_stop_finding(oa_page_id page) {
  OpenArcShellWebKitPage* found = Page(page);
  found.findGeneration += 1;
  found.findText = nil;
  [found.pendingFinds removeAllObjects];
  found.findOrdinal = 0;
  [View(page) evaluateJavaScript:@"getSelection().removeAllRanges()" completionHandler:nil];
}

/// The page's zoom: 1 is 100 %.
double oa_webkit_page_zoom(oa_page_id page) {
  WKWebView* webView = View(page);
  return webView ? webView.pageZoom : 1;
}

void oa_webkit_page_set_zoom(oa_page_id page, double zoom) {
  View(page).pageZoom = zoom;
}

/// Runs `script` in the page; `done` gets its value as text, NULL for none or an error.
bool oa_webkit_page_dark_mode(oa_page_id page, bool on) {
  WKWebView* view = View(page);
  if (!view || !AppearanceScript()) {
    return false;
  }
  NSString* call = on ? @"window.__openArcAdaptiveDarkMode?.set(true)" : @"window.__openArcAdaptiveDarkMode?.set(false)";
  // The main document may have loaded before the feature was first enabled.
  NSString* script = [NSString stringWithFormat:@"%@\n;\n%@", AppearanceScript(), call];
  [view evaluateJavaScript:script inFrame:nil inContentWorld:AppearanceWorld() completionHandler:nil];
  for (WKFrameInfo* frame in Page(page).appearanceFrames) {
    [view evaluateJavaScript:call inFrame:frame inContentWorld:AppearanceWorld() completionHandler:nil];
  }
  return true;
}

void oa_webkit_page_evaluate(oa_page_id page, const char* script, void (*done)(void* context, const char* value),
                             void* context) {
  WKWebView* webView = View(page);
  if (!webView) {
    done(context, NULL);
    return;
  }
  [webView evaluateJavaScript:String(script)
            completionHandler:^(id value, NSError* error) {
              NSString* text = ValueText(value);
              done(context, text ? text.UTF8String : NULL);
            }];
}

static void Snapshot(WKWebView* webView, WKSnapshotConfiguration* configuration,
                     void (^done)(NSData* _Nullable png)) {
  if (!webView) {
    done(nil);
    return;
  }
  [webView takeSnapshotWithConfiguration:configuration
                       completionHandler:^(NSImage* image, NSError* error) {
                         done(image ? PNGData(image) : nil);
                       }];
}

/// The whole page at most `pixel_width` pixels wide as PNG data, scaled by WebKit, for the tab switcher.
void oa_webkit_page_capture_preview(oa_page_id page, double pixel_width,
                                    void (*done)(void* context, const uint8_t* bytes, size_t length), void* context) {
  WKWebView* webView = View(page);
  WKSnapshotConfiguration* configuration = [[WKSnapshotConfiguration alloc] init];
  const double scale = webView.window.backingScaleFactor ?: 2;
  configuration.snapshotWidth = @(MIN(webView.bounds.size.width, pixel_width / scale));
  Snapshot(webView, configuration, ^(NSData* png) {
    done(context, png.bytes, png.length);
  });
}

/// The part of the page in `x`, `y`, `width`, `height` as fractions of its view, y downward.
void oa_webkit_page_capture_region(oa_page_id page, double x, double y, double width, double height,
                                   void (*done)(void* context, const uint8_t* bytes, size_t length), void* context) {
  WKWebView* webView = View(page);
  const NSRect bounds = webView.bounds;
  WKSnapshotConfiguration* configuration = [[WKSnapshotConfiguration alloc] init];
  configuration.rect = NSMakeRect(bounds.size.width * x, bounds.size.height * y, bounds.size.width * width,
                                  bounds.size.height * height);
  Snapshot(webView, configuration, ^(NSData* png) {
    done(context, png.bytes, png.length);
  });
}

void oa_webkit_page_set_muted(oa_page_id page, bool muted) {
  WKWebView* webView = View(page);
  // `_setPageMuted:` takes _WKMediaMutedState, whose audio bit is 1.
  if ([webView respondsToSelector:@selector(_setPageMuted:)]) {
    [(id)webView _setPageMuted:muted ? 1 : 0];
  }
}

void oa_webkit_page_set_media_volume(oa_page_id page, double volume) {
  OpenArcShellWebKitPage* found = Page(page);
  [View(page) evaluateJavaScript:[NSString stringWithFormat:@"window.%@?.('volume', %f)", found.mediaToken, volume]
               completionHandler:nil];
}

/// play, pause, previoustrack, nexttrack, togglemicrophone or togglecamera.
void oa_webkit_page_control_media(oa_page_id page, const char* action) {
  OpenArcShellWebKitPage* found = Page(page);
  [View(page) evaluateJavaScript:[NSString stringWithFormat:@"window.%@?.(%@)", found.mediaToken,
                                                            JSONLiteral(String(action))]
               completionHandler:nil];
}

void oa_webkit_page_set_picture_in_picture(oa_page_id page, bool active) {
  NSString* script = [NSString
      stringWithFormat:@"(() => { const v = [...document.querySelectorAll('video')].find((e) => !e.paused) || document.querySelector('video');\n"
                        "if (v && v.webkitSupportsPresentationMode && v.webkitSupportsPresentationMode('picture-in-picture'))\n"
                        "v.webkitSetPresentationMode(%@); })()",
                       active ? @"'picture-in-picture'" : @"'inline'"];
  [View(page) evaluateJavaScript:script completionHandler:nil];
}

/// The print panel for the page, as a sheet on its window.
void oa_webkit_page_print(oa_page_id page) {
  WKWebView* webView = View(page);
  NSWindow* window = webView.window;
  if (!window) {
    return;
  }
  NSPrintOperation* operation = [webView printOperationWithPrintInfo:NSPrintInfo.sharedPrintInfo];
  operation.view.frame = webView.bounds;
  [operation runOperationModalForWindow:window delegate:nil didRunSelector:NULL contextInfo:NULL];
}

// Match the actual store, including a popup's inherited store, while the prompt is still live.
// The private store can run a regular profile's extensions but must never inherit its permissions.
bool oa_webkit_permission_matches(oa_page_id page, uint64_t prompt, const char* profile) {
  OpenArcShellWebKitPage* owner = Page(page);
  return owner && !owner.closed && !owner.privateDownloads && profile && *profile &&
         [g_prompt_pages[@(prompt)] isEqualToNumber:@(page)] && [owner.downloadProfile isEqualToString:String(profile)];
}

/// Answers a prompt the layer asked the shell for: 1 allows, 0 blocks, -1 closes it without an answer.
void oa_webkit_permission_answer(uint64_t prompt, int answer) {
  void (^decision)(int) = g_prompt_decisions[@(prompt)];
  NSNumber* page = g_prompt_pages[@(prompt)];
  [g_prompt_decisions removeObjectForKey:@(prompt)];
  [g_prompt_pages removeObjectForKey:@(prompt)];
  if (page) {
    [Page(page.unsignedLongLongValue).prompts removeObject:@(prompt)];
  }
  if (decision) {
    decision(answer);
  }
}

void oa_webkit_download_cancel(uint32_t download) {
  [OpenArcShellWebKitDownloads.shared cancel:download];
}

/// The page's WebContent process, for the task manager; 0 without one.
int32_t oa_webkit_page_process_id(oa_page_id page) {
  WKWebView* webView = View(page);
  return [webView respondsToSelector:@selector(_webProcessIdentifier)] ? [(id)webView _webProcessIdentifier] : 0;
}

/// The certificates of the page's connection, leaf first, each certificate's DER bytes handed to `add` with `list`.
void oa_webkit_page_certificate_chain(oa_page_id page, void (*add)(void* list, const uint8_t* bytes, size_t length),
                                      void* list) {
  SecTrustRef trust = View(page).serverTrust;
  if (!trust) {
    return;
  }
  CFArrayRef chain = SecTrustCopyCertificateChain(trust);
  if (!chain) {
    return;
  }
  for (CFIndex index = 0; index < CFArrayGetCount(chain); index++) {
    SecCertificateRef certificate = (SecCertificateRef)CFArrayGetValueAtIndex(chain, index);
    NSData* data = CFBridgingRelease(SecCertificateCopyData(certificate));
    add(list, data.bytes, data.length);
  }
  CFRelease(chain);
}

/// Web Inspector for the page, docked as WebKit shows it, on `panel` ("console" shows the console); NULL opens or
/// closes it.
void oa_webkit_page_show_devtools(oa_page_id page, const char* panel) {
  WKWebView* webView = View(page);
  id inspector = [webView respondsToSelector:@selector(_inspector)] ? [(id)webView _inspector] : nil;
  if (!inspector) {
    return;
  }
  if (!panel && [inspector respondsToSelector:@selector(isVisible)] && [inspector isVisible]) {
    [inspector close];
  } else if (panel && strcmp(panel, "console") == 0 && [inspector respondsToSelector:@selector(showConsole)]) {
    [inspector showConsole];
  } else {
    [inspector show];
  }
}

/// Sends an editing or text action (`copyToFindPboard:`, `centerSelectionInVisibleArea:`) to the page's view.
bool oa_webkit_page_send_action(oa_page_id page, const char* selector) {
  WKWebView* webView = View(page);
  if (!webView || !selector) {
    return false;
  }
  return [webView tryToPerform:NSSelectorFromString(String(selector)) with:nil];
}

/// Saves the page to `path`: 0 and 1 as a web archive with its files, 2 its HTML only.
bool oa_webkit_page_save(oa_page_id page, const char* path, int format) {
  WKWebView* webView = View(page);
  NSString* destination = String(path);
  if (!webView || destination.length == 0) {
    return false;
  }
  if (format == 2) {
    [webView evaluateJavaScript:@"document.documentElement.outerHTML"
              completionHandler:^(id value, NSError* error) {
                [[ValueText(value) dataUsingEncoding:NSUTF8StringEncoding] writeToFile:destination atomically:YES];
              }];
    return true;
  }
  [webView createWebArchiveDataWithCompletionHandler:^(NSData* data, NSError* error) {
    [data writeToFile:destination atomically:YES];
  }];
  return true;
}

/// The page's back and forward history, oldest first, as `Page.getNavigationHistory` answers it.
static NSDictionary* NavigationHistory(WKWebView* webView) {
  WKBackForwardList* list = webView.backForwardList;
  NSMutableArray<WKBackForwardListItem*>* items = [NSMutableArray arrayWithArray:list.backList];
  if (list.currentItem) {
    [items addObject:list.currentItem];
  }
  [items addObjectsFromArray:list.forwardList];
  NSMutableArray* entries = [NSMutableArray array];
  [items enumerateObjectsUsingBlock:^(WKBackForwardListItem* item, NSUInteger index, BOOL* stop) {
    [entries addObject:@{
      @"id" : @(index),
      @"url" : item.URL.absoluteString ?: @"",
      @"userTypedURL" : item.initialURL.absoluteString ?: @"",
      @"title" : item.title ?: @""
    }];
  }];
  return @{@"currentIndex" : @(list.backList.count), @"entries" : entries};
}

static NSDictionary* CookieJSON(NSHTTPCookie* cookie) {
  NSMutableDictionary* answer = [@{
    @"name" : cookie.name,
    @"value" : cookie.value,
    @"domain" : cookie.domain,
    @"path" : cookie.path,
    @"expires" : cookie.expiresDate ? @(cookie.expiresDate.timeIntervalSince1970) : @(-1),
    @"httpOnly" : @(cookie.HTTPOnly),
    @"secure" : @(cookie.secure),
    @"session" : @(cookie.sessionOnly),
  } mutableCopy];
  if (cookie.sameSitePolicy) {
    answer[@"sameSite"] = [cookie.sameSitePolicy isEqualToString:NSHTTPCookieSameSiteStrict] ? @"Strict" : @"Lax";
  }
  return answer;
}

static BOOL CookieMatchesHost(NSHTTPCookie* cookie, NSString* host) {
  NSString* domain = cookie.domain.lowercaseString;
  NSString* bare = [domain hasPrefix:@"."] ? [domain substringFromIndex:1] : domain;
  host = host.lowercaseString;
  return [host isEqualToString:bare] || [host hasSuffix:[@"." stringByAppendingString:bare]];
}

/// Sets cookies given as DevTools' `Network.Cookie`s into `store`; with `keep`, those the store has (same name,
/// domain and path) stay, as `BrowserEngineCookieTransfer.cookiesToAdd` keeps them. `done` runs on the main thread.
static void SetCookies(WKHTTPCookieStore* store, NSArray* incoming, BOOL keep, void (^done)(void)) {
  NSMutableArray<NSHTTPCookie*>* made = [NSMutableArray array];
  for (NSDictionary* cookie in incoming) {
    if (![cookie isKindOfClass:NSDictionary.class]) {
      continue;
    }
    NSMutableDictionary* properties = [NSMutableDictionary dictionary];
    properties[NSHTTPCookieName] = cookie[@"name"];
    properties[NSHTTPCookieValue] = cookie[@"value"] ?: @"";
    properties[NSHTTPCookieDomain] = cookie[@"domain"] ?: [NSURL URLWithString:cookie[@"url"] ?: @""].host;
    properties[NSHTTPCookiePath] = cookie[@"path"] ?: @"/";
    if ([cookie[@"secure"] boolValue]) {
      properties[NSHTTPCookieSecure] = @"TRUE";
    }
    if ([cookie[@"httpOnly"] boolValue]) {
      properties[@"HttpOnly"] = @"TRUE";
    }
    if ([cookie[@"expires"] doubleValue] > 0) {
      properties[NSHTTPCookieExpires] = [NSDate dateWithTimeIntervalSince1970:[cookie[@"expires"] doubleValue]];
    }
    NSString* sameSite = cookie[@"sameSite"];
    if ([sameSite isEqualToString:@"Strict"]) {
      properties[NSHTTPCookieSameSitePolicy] = NSHTTPCookieSameSiteStrict;
    } else if ([sameSite isEqualToString:@"Lax"]) {
      properties[NSHTTPCookieSameSitePolicy] = NSHTTPCookieSameSiteLax;
    }
    NSHTTPCookie* one = properties[NSHTTPCookieName] && properties[NSHTTPCookieDomain]
                            ? [NSHTTPCookie cookieWithProperties:properties]
                            : nil;
    if (one) {
      [made addObject:one];
    }
  }
  void (^add)(NSSet<NSString*>*) = ^(NSSet<NSString*>* present) {
    dispatch_group_t group = dispatch_group_create();
    for (NSHTTPCookie* cookie in made) {
      if ([present containsObject:[NSString stringWithFormat:@"%@\t%@\t%@", cookie.name, cookie.domain, cookie.path]]) {
        continue;
      }
      dispatch_group_enter(group);
      [store setCookie:cookie
          completionHandler:^{
            dispatch_group_leave(group);
          }];
    }
    dispatch_group_notify(group, dispatch_get_main_queue(), done);
  };
  if (!keep) {
    add([NSSet set]);
    return;
  }
  [store getAllCookies:^(NSArray<NSHTTPCookie*>* existing) {
    NSMutableSet<NSString*>* present = [NSMutableSet set];
    for (NSHTTPCookie* cookie in existing) {
      [present addObject:[NSString stringWithFormat:@"%@\t%@\t%@", cookie.name, cookie.domain, cookie.path]];
    }
    add(present);
  }];
}

/// Only the explicitly named profile. Never fall back to the app's default or private store.
void oa_webkit_clear_site_data(const char* profile_key, void (*done)(void*, bool), void* context) {
  NSString* key = String(profile_key);
  WKWebsiteDataStore* store = key.length ? DataStore(key) : nil;
  if (!store) {
    done(context, false);
    return;
  }
  NSSet* types = [NSSet setWithArray:@[
    WKWebsiteDataTypeCookies, WKWebsiteDataTypeSessionStorage, WKWebsiteDataTypeLocalStorage,
    WKWebsiteDataTypeIndexedDBDatabases, WKWebsiteDataTypeWebSQLDatabases, WKWebsiteDataTypeFileSystem,
    WKWebsiteDataTypeServiceWorkerRegistrations, WKWebsiteDataTypeDiskCache, WKWebsiteDataTypeMemoryCache,
    WKWebsiteDataTypeFetchCache
  ]];
  [store removeDataOfTypes:types modifiedSince:NSDate.distantPast completionHandler:^{
    done(context, true);
  }];
}

/// Adds Chromium's cookies (DevTools' `Network.Cookie`s as JSON) to the WebKit store of the profile at `profile_key`,
/// or to private pages' store, keeping the ones the store has, as the Mac app's tabs carry a site's sign-in to WebKit
/// when they move there. `done` runs on the main thread once they are in.
void oa_webkit_store_add_cookies(const char* profile_key, bool ephemeral, const char* cookies_json,
                                 void (*done)(void* context), void* context) {
  if (ephemeral && !g_ephemeral_store) {
    g_ephemeral_store = [WKWebsiteDataStore nonPersistentDataStore];
  }
  WKWebsiteDataStore* store = ephemeral ? g_ephemeral_store : DataStore(String(profile_key));
  NSData* data = [String(cookies_json) dataUsingEncoding:NSUTF8StringEncoding];
  id cookies = data ? [NSJSONSerialization JSONObjectWithData:data options:0 error:nil] : nil;
  SetCookies(store.httpCookieStore, [cookies isKindOfClass:NSArray.class] ? cookies : @[], YES, ^{
    done(context);
  });
}

/// The DevTools protocol methods the shell and the agent CLI need from a WebKit page, answered as Chromium answers
/// them; other methods answer NULL, as a page without DevTools does.
void oa_webkit_page_devtools(oa_page_id page, const char* method_text, const char* params_text,
                             void (*done)(void* context, const char* value), void* context) {
  WKWebView* webView = View(page);
  OpenArcShellWebKitPage* found = Page(page);
  NSString* method = String(method_text);
  NSData* paramsData = [String(params_text) dataUsingEncoding:NSUTF8StringEncoding];
  NSDictionary* params = paramsData ? [NSJSONSerialization JSONObjectWithData:paramsData options:0 error:nil] : nil;
  if (![params isKindOfClass:NSDictionary.class]) {
    params = @{};
  }
  void (^answer)(id) = ^(id object) {
    NSString* text = object ? JSONText(object) : nil;
    done(context, text ? text.UTF8String : NULL);
  };
  if (!webView) {
    answer(nil);
    return;
  }
  WKHTTPCookieStore* cookies = webView.configuration.websiteDataStore.httpCookieStore;
  if ([method isEqualToString:@"Runtime.evaluate"]) {
    NSString* expression = params[@"expression"];
    if (![expression isKindOfClass:NSString.class]) {
      answer(nil);
      return;
    }
    [webView callAsyncJavaScript:@"return await (0, eval)(__openArcExpression);"
                       arguments:@{@"__openArcExpression" : expression}
                         inFrame:nil
                  inContentWorld:WKContentWorld.pageWorld
               completionHandler:^(id value, NSError* error) {
                 if (error) {
                   NSString* message = error.userInfo[@"WKJavaScriptExceptionMessage"] ?: error.localizedDescription;
                   answer(@{@"exceptionDetails" : @{@"text" : message, @"exception" : @{@"description" : message}}});
                   return;
                 }
                 id json = value ?: NSNull.null;
                 if (json != NSNull.null && ![NSJSONSerialization isValidJSONObject:@[ json ]]) {
                   json = [json description];
                 }
                 NSString* type = json == NSNull.null                                     ? @"object"
                                  : [json isKindOfClass:NSString.class]                   ? @"string"
                                  : [json isKindOfClass:NSNumber.class]
                                      ? (CFGetTypeID((__bridge CFTypeRef)json) == CFBooleanGetTypeID() ? @"boolean"
                                                                                                       : @"number")
                                      : @"object";
                 answer(@{@"result" : @{@"type" : type, @"value" : json}});
               }];
  } else if ([method isEqualToString:@"Page.captureScreenshot"]) {
    // The visible page; `clip` (CSS pixels of the document) narrows it to what of that rectangle shows.
    NSDictionary* clip = [params[@"clip"] isKindOfClass:NSDictionary.class] ? params[@"clip"] : nil;
    void (^capture)(WKSnapshotConfiguration*) = ^(WKSnapshotConfiguration* configuration) {
      Snapshot(webView, configuration, ^(NSData* png) {
        answer(png ? @{@"data" : [png base64EncodedStringWithOptions:0]} : nil);
      });
    };
    if (!clip) {
      capture(nil);
      return;
    }
    [webView evaluateJavaScript:@"[scrollX, scrollY]"
              completionHandler:^(id value, NSError* error) {
                NSArray* scroll = [value isKindOfClass:NSArray.class] && [value count] == 2 ? value : @[ @0, @0 ];
                const double zoom = webView.pageZoom * webView.magnification;
                WKSnapshotConfiguration* configuration = [[WKSnapshotConfiguration alloc] init];
                configuration.rect = NSIntersectionRect(
                    NSMakeRect(([clip[@"x"] doubleValue] - [scroll[0] doubleValue]) * zoom,
                               ([clip[@"y"] doubleValue] - [scroll[1] doubleValue]) * zoom,
                               [clip[@"width"] doubleValue] * zoom, [clip[@"height"] doubleValue] * zoom),
                    webView.bounds);
                if (NSIsEmptyRect(configuration.rect)) {
                  answer(nil);
                  return;
                }
                capture(configuration);
              }];
  } else if ([method isEqualToString:@"Page.printToPDF"]) {
    [webView createPDFWithConfiguration:nil
                      completionHandler:^(NSData* pdf, NSError* error) {
                        answer(pdf ? @{@"data" : [pdf base64EncodedStringWithOptions:0]} : nil);
                      }];
  } else if ([method isEqualToString:@"Page.reload"]) {
    oa_webkit_page_command(page, [params[@"ignoreCache"] boolValue] ? 4 : 2);
    answer(@{});
  } else if ([method isEqualToString:@"Page.getNavigationHistory"]) {
    answer(NavigationHistory(webView));
  } else if ([method isEqualToString:@"Page.navigateToHistoryEntry"]) {
    WKBackForwardList* list = webView.backForwardList;
    const NSInteger offset = [params[@"entryId"] integerValue] - (NSInteger)list.backList.count;
    WKBackForwardListItem* item = [list itemAtIndex:offset];
    if (item) {
      [webView goToBackForwardListItem:item];
    }
    answer(item ? @{} : nil);
  } else if ([method isEqualToString:@"Page.getLayoutMetrics"]) {
    [webView evaluateJavaScript:@"[innerWidth, innerHeight, scrollX, scrollY, document.documentElement.scrollWidth, "
                                 "document.documentElement.scrollHeight]"
              completionHandler:^(id value, NSError* error) {
                NSArray* numbers = [value isKindOfClass:NSArray.class] && [value count] == 6 ? value : nil;
                if (!numbers) {
                  answer(nil);
                  return;
                }
                NSDictionary* viewport = @{
                  @"pageX" : numbers[2],
                  @"pageY" : numbers[3],
                  @"clientWidth" : numbers[0],
                  @"clientHeight" : numbers[1]
                };
                NSDictionary* content = @{@"x" : @0, @"y" : @0, @"width" : numbers[4], @"height" : numbers[5]};
                answer(@{
                  @"layoutViewport" : viewport,
                  @"cssLayoutViewport" : viewport,
                  @"contentSize" : content,
                  @"cssContentSize" : content
                });
              }];
  } else if ([method isEqualToString:@"Network.getCookies"]) {
    NSArray<NSString*>* urls = [params[@"urls"] isKindOfClass:NSArray.class] ? params[@"urls"] : nil;
    if (!urls.count && webView.URL) {
      urls = @[ webView.URL.absoluteString ];
    }
    [cookies getAllCookies:^(NSArray<NSHTTPCookie*>* all) {
      NSMutableArray* matching = [NSMutableArray array];
      for (NSHTTPCookie* cookie in all) {
        for (NSString* url in urls) {
          NSString* host = [NSURL URLWithString:url].host;
          if (host && CookieMatchesHost(cookie, host)) {
            [matching addObject:CookieJSON(cookie)];
            break;
          }
        }
      }
      answer(@{@"cookies" : matching});
    }];
  } else if ([method isEqualToString:@"Network.setCookies"]) {
    SetCookies(cookies, [params[@"cookies"] isKindOfClass:NSArray.class] ? params[@"cookies"] : @[], NO, ^{
      answer(@{});
    });
  } else if ([method isEqualToString:@"Network.deleteCookies"]) {
    NSString* name = params[@"name"];
    NSString* host = [params[@"domain"] length] ? params[@"domain"] : [NSURL URLWithString:params[@"url"] ?: @""].host;
    [cookies getAllCookies:^(NSArray<NSHTTPCookie*>* all) {
      dispatch_group_t group = dispatch_group_create();
      for (NSHTTPCookie* cookie in all) {
        if ((name.length && ![cookie.name isEqualToString:name]) || (host.length && !CookieMatchesHost(cookie, host))) {
          continue;
        }
        dispatch_group_enter(group);
        [cookies deleteCookie:cookie
            completionHandler:^{
              dispatch_group_leave(group);
            }];
      }
      dispatch_group_notify(group, dispatch_get_main_queue(), ^{
        answer(@{});
      });
    }];
  } else if ([method isEqualToString:@"Network.clearBrowserCache"]) {
    NSSet* types = [NSSet setWithArray:@[ WKWebsiteDataTypeDiskCache, WKWebsiteDataTypeMemoryCache ]];
    [webView.configuration.websiteDataStore removeDataOfTypes:types
                                                modifiedSince:NSDate.distantPast
                                            completionHandler:^{
                                              answer(@{});
                                            }];
  } else if ([method isEqualToString:@"Input.insertText"]) {
    if (!webView.window) {
      answer(nil);
      return;
    }
    InsertText(webView, params[@"text"]);
    answer(@{});
  } else if ([method isEqualToString:@"Input.dispatchKeyEvent"]) {
    if (!webView.window) {
      answer(nil);
      return;
    }
    DispatchKey(webView, params);
    answer(@{});
  } else if ([method isEqualToString:@"Input.dispatchMouseEvent"]) {
    if (!webView.window) {
      answer(nil);
      return;
    }
    [webView evaluateJavaScript:@"[innerWidth, innerHeight]"
              completionHandler:^(id value, NSError* error) {
                NSArray* size = [value isKindOfClass:NSArray.class] && [value count] == 2 ? value : nil;
                if (!size || [size[0] doubleValue] <= 0 || [size[1] doubleValue] <= 0 || found.closed) {
                  answer(nil);
                  return;
                }
                DispatchMouse(webView, params, CGSizeMake([size[0] doubleValue], [size[1] doubleValue]));
                answer(@{});
              }];
  } else {
    answer(nil);
  }
}

/// The blocker's list `name`, compiled from `json` (WebKit's content rules) unless WebKit's store holds `identifier`
/// already (`json` NULL only looks it up); pages pick it up as they navigate.
void oa_webkit_set_content_rules(const char* name, const char* identifier, const char* json) {
  NSString* listName = String(name);
  NSString* listIdentifier = String(identifier);
  NSString* encoded = json ? String(json) : nil;
  WKContentRuleListStore* store = WKContentRuleListStore.defaultStore;
  if (!g_rule_lists) {
    g_rule_lists = [NSMutableDictionary dictionary];
  }
  void (^install)(WKContentRuleList*) = ^(WKContentRuleList* list) {
    g_rule_lists[listName] = list;
    // Older compilations of the same list go.
    NSString* prefix = [NSString stringWithFormat:@"openarc-shell.%@.", listName];
    [store getAvailableContentRuleListIdentifiers:^(NSArray<NSString*>* identifiers) {
      for (NSString* old in identifiers) {
        if ([old hasPrefix:prefix] && ![old isEqualToString:listIdentifier]) {
          [store removeContentRuleListForIdentifier:old
                                  completionHandler:^(NSError* error){
                                  }];
        }
      }
    }];
  };
  [store lookUpContentRuleListForIdentifier:listIdentifier
                          completionHandler:^(WKContentRuleList* found, NSError* error) {
                            if (found) {
                              install(found);
                              return;
                            }
                            if (!encoded) {
                              return;
                            }
                            [store compileContentRuleListForIdentifier:listIdentifier
                                                encodedContentRuleList:encoded
                                                     completionHandler:^(WKContentRuleList* list, NSError* failure) {
                                                       if (list) {
                                                         install(list);
                                                       } else {
                                                         NSLog(@"OpenArc: content rules %@ not compiled: %@", listName,
                                                               failure);
                                                       }
                                                     }];
                          }];
}

/// Whether WebKit's store holds the compiled list `identifier`; `done` gets the answer.
void oa_webkit_has_content_rules(const char* identifier, void (*done)(void* context, bool found), void* context) {
  [WKContentRuleListStore.defaultStore lookUpContentRuleListForIdentifier:String(identifier)
                                                        completionHandler:^(WKContentRuleList* list, NSError* error) {
                                                          done(context, list != nil);
                                                        }];
}

/// Runs `function` with `context` on the main thread's next turn.
void oa_webkit_run_on_main(void (*function)(void* context), void* context) {
  dispatch_async_f(dispatch_get_main_queue(), context, function);
}
