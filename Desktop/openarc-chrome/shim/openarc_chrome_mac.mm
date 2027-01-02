// The GPUI shell's side of OpenArc's Chrome engine on macOS: loads Chrome's framework with OpenArc's layer,
// runs ChromeMain, and makes and drives pages through the contract in BrowserChromeEngine.h.

#import <Cocoa/Cocoa.h>

#include "Shared/BrowserMediaMessages.h"
#include "Shared/BrowserProtectedMedia.h"

#include <dlfcn.h>
#include <stddef.h>
#include <stdint.h>

#import "Browser/BrowserPageHistory.h"
#import "Browser/ChromeEngine/BrowserChromeEngine.h"
#import "Browser/LadybirdEngine/BrowserLadybirdEngine.h"

// The application provides this bridge. The standalone library also runs without it.
@protocol OpenArcDownloadLocationBridge
+ (NSString*)directoryForProfilePath:(NSString*)profile;
+ (void)followDownloadFolders:(void (^)(NSString* (^resolve)(NSString*)))install;
@end

@protocol OpenArcBatterySaver
+ (void)startWithEnabled:(BOOL)enabled apply:(void (^)(BOOL))apply;
+ (void)setEnabled:(BOOL)enabled;
+ (void)stop;
@end

static Class<OpenArcBatterySaver> g_battery_saver;

typedef uint64_t oa_page_id;

/// The shell's page callbacks, plus pages Chrome opened with their contents.
typedef struct oa_chrome_callbacks {
  void* context;
  void (*page_created)(void* context, oa_page_id page);
  void (*address_changed)(void* context, oa_page_id page, const char* url);
  void (*title_changed)(void* context, oa_page_id page, const char* title);
  void (*favicon_changed)(void* context, oa_page_id page, const char* url);
  void (*loading_changed)(void* context, oa_page_id page, bool loading, bool can_go_back, bool can_go_forward);
  void (*open_requested)(void* context, oa_page_id opener, const char* url, bool foreground);
  void (*page_focused)(void* context, oa_page_id page);
  void (*page_closed)(void* context, oa_page_id page);
  void (*all_pages_closed)(void* context);
  void (*page_opened)(void* context, oa_page_id opener, oa_page_id page, const char* url, bool foreground);
  void (*find_result)(void* context, oa_page_id page, int64_t matches, int64_t active, bool final_update);
  void (*audible_changed)(void* context, oa_page_id page, bool audible);
  void (*permission_requested)(void* context, oa_page_id page, uint64_t prompt, const char* origin, const char* kinds);
  void (*permission_withdrawn)(void* context, oa_page_id page, uint64_t prompt);
  void (*password_submitted)(void* context, oa_page_id page, const char* url, const char* username,
                             const char* password);
  void (*password_form_found)(void* context, oa_page_id page, const char* frame, const char* url);
  void (*download_updated)(void* context, oa_page_id page, uint32_t download, const char* file_name, const char* url,
                           const char* path, int64_t received_bytes, int64_t total_bytes, int64_t bytes_per_second,
                           int state, const char* profile_path);
  /// What the page plays: `playing` while a player of it plays, `video` when one has a picture, `title` the
  /// Media Session's or empty.
  void (*media_changed)(void* context, oa_page_id page, bool audible, bool playing, bool paused, bool video,
                        const char* title);
  void (*picture_in_picture_changed)(void* context, oa_page_id page, bool active);
  void (*capture_changed)(void* context, oa_page_id page, bool video, bool audio);
  /// The scripts a frame's new document runs as it starts, in the page's own world: the shell hands each to `add`
  /// with `list`, in order, before it returns.
  void (*document_scripts)(void* context, oa_page_id page, const char* frame_url, const char* document_url,
                           bool main_frame, void (*add)(void* list, const char* script), void* list);
  /// The link under the pointer, empty when it leaves one.
  void (*status_changed)(void* context, oa_page_id page, const char* url);
  /// The page's renderer crashed or was killed; `status` is Chromium's termination status.
  void (*render_process_gone)(void* context, oa_page_id page, int status);
  /// The page entered or left fullscreen through the Fullscreen API; the shell gives it the whole window.
  void (*fullscreen_changed)(void* context, oa_page_id page, bool fullscreen);
  /// A key press goes to the page before the menus (`unhandled` false), or the page left it and it goes on to them
  /// (`unhandled` true): its characters without modifiers, lowercased, and `NSEventModifierFlags`. A shortcut that
  /// never comes back is one the page kept for itself.
  void (*key_offered)(void* context, oa_page_id page, uint16_t key_code, const char* characters, uint64_t modifiers,
                      bool unhandled);
  /// The page's connection as Chromium's security_state::SecurityLevel numbers it (0 none, 3 secure, 5 dangerous,
  /// 6 warning), -1 where the engine can't say.
  void (*security_changed)(void* context, oa_page_id page, const char* url, int level);
  void (*action_popup)(void* context, oa_page_id page, const char* url, uint64_t request);
  bool (*extension_panel)(void* context, oa_page_id page, const char* url, bool open, bool contextual);
  /// The person stayed on a page that `oa_chrome_page_close_asking` was closing.
  void (*close_kept)(void* context, oa_page_id page);
} oa_chrome_callbacks;

// Keep the callback signatures in the same slots as mac.rs.
static_assert(offsetof(oa_chrome_callbacks, key_offered) == 25 * sizeof(void*));
static_assert(offsetof(oa_chrome_callbacks, security_changed) == 26 * sizeof(void*));
static_assert(offsetof(oa_chrome_callbacks, action_popup) == 27 * sizeof(void*));

static_assert(offsetof(oa_chrome_callbacks, extension_panel) == 28 * sizeof(void*));
static oa_chrome_callbacks g_callbacks;
// Page events cross the GPUI queue. A page can close before a window consumes
// its request, so keep replies on the main thread and expire orphaned ones.
static uint64_t g_next_popup;
static NSMutableDictionary<NSNumber*, void (^)(BOOL)>* g_popup_replies;

static void FinishPopup(uint64_t request, BOOL shown) {
  void (^reply)(BOOL) = g_popup_replies[@(request)];
  if (reply) {
    [g_popup_replies removeObjectForKey:@(request)];
    reply(shown);
  }
}
// The answers the shell's permission prompts give, by prompt.
static NSMutableDictionary<NSNumber*, void (^)(NSNumber* _Nullable)>* g_permission_decisions;
static BrowserChromeEngineMainFunction g_main;
static NSMutableDictionary<NSNumber*, id<BrowserChromePage>>* g_pages;
static NSMutableDictionary<NSNumber*, id>* g_delegates;
static oa_page_id g_next_page = 1;

/// Ladybird's pages are BrowserChromePages too (BrowserLadybirdEngine.h), kept and driven here beside Chrome's. Their
/// ids carry this bit (openarc_chrome::LADYBIRD_PAGE_TAG), and so do their permission prompts, so the shell tells them
/// apart from Chrome's; their downloads carry kLadybirdDownloadTag.
static const oa_page_id kLadybirdPageTag = 2ull << 40;
static const uint32_t kLadybirdDownloadTag = 0x80000000u;
/// Whether Ladybird runs in this process (oa_ladybird_start).
static bool g_ladybird_running = false;

static oa_page_id NextPageID(oa_page_id tag) {
  return (g_next_page++) | tag;
}

static const char* Text(NSString* text) {
  return text.UTF8String ?: "";
}

static Class<BrowserChromeEngine> Engine(void) {
  return (Class<BrowserChromeEngine>)NSClassFromString(@"OpenArcChromeEngine");
}

static Class<BrowserLadybirdEngine> LadybirdEngine(void) {
  return g_ladybird_running ? (Class<BrowserLadybirdEngine>)NSClassFromString(@"OpenArcLadybirdEngine") : nil;
}

static oa_page_id Register(id<BrowserChromePage> page, oa_page_id tag);

/// Where an Option-Command-clicked link goes when the person set it to open in a small window.
static void (*g_small_window_link)(void* context, const char* url);
static void* g_small_window_link_context;
/// Where a Shift-clicked link goes: Peek, over the page's window.
static void (*g_peek_link)(void* context, oa_page_id page, const char* url);
static void* g_peek_link_context;
/// Whether a clicked link goes to Peek instead of its pinned tab's page, as the setting for links to other sites asks.
static bool (*g_peeks_link)(void* context, oa_page_id page, const char* from, const char* url);
static void* g_peeks_link_context;
/// Where a web sign-in's callback (`openarc-auth:`) goes instead of the page.
static void (*g_sign_in_callback)(void* context, oa_page_id page, const char* url);
static void* g_sign_in_callback_context;

/// The shell's layout of a page's context menu: from what is under the pointer and Chrome's own items, both as JSON,
/// the items as JSON (`BrowserChromeEngine.h`), freed with `g_context_menu_free`; null for Chrome's own menu.
static char* (*g_context_menu_items)(void* context, oa_page_id page, const char* menu_context, const char* chrome_items);
static void (*g_context_menu_free)(char* items);
/// One of the shell's own items of the menu was chosen.
static void (*g_context_menu_command)(void* context, oa_page_id page, const char* command);
static void* g_context_menu_context;

/// Developer Tools the engine is about to show for a page (`window`, an NSWindow the shim hid and made a child of the
/// page's window).
static void (*g_devtools_shown)(void* context, oa_page_id page, void* window);
static void* g_devtools_context;

/// A page's getDisplayMedia() for the shell's picker, and the tab each page shares, which the shell offers Share This
/// Tab Instead against. The picker's answer goes to the engine's completion, kept by request.
static void (*g_display_media_requested)(void* context, oa_page_id page, uint64_t request, const char* origin);
static void (*g_tab_share_changed)(void* context, oa_page_id page, oa_page_id shared);
static void* g_display_share_context;
static NSMutableDictionary<NSNumber*, void (^)(NSString* _Nullable)>* g_display_media_completions;
static uint64_t g_next_display_media_request = 1;
static NSMutableDictionary<NSNumber*, NSNumber*>* g_display_media_owners;

static void CancelDisplayRequests(oa_page_id page) {
  for (NSNumber* request in [g_display_media_owners allKeysForObject:@(page)]) {
    void (^completion)(NSString* _Nullable) = g_display_media_completions[request];
    [g_display_media_completions removeObjectForKey:request];
    [g_display_media_owners removeObjectForKey:request];
    if (completion) {
      completion(nil);
    }
  }
}

/// The app's passkey requests through Google Chrome (BrowserGPUIPasskeys.swift).
@protocol OpenArcPasskeysHost <NSObject>
@property(class, nonatomic, readonly) BOOL isOn;
@property(class, nonatomic, readonly) BOOL isChromeInstalled;
- (void)receive:(NSString*)json
         address:(NSString*)address
          window:(NSWindow*)window
           keeps:(BOOL (^)(NSString* relyingParty, NSArray<NSData*>* credentialIDs))keeps
    offersOthers:(void (^)(BOOL))offersOthers
            send:(void (^)(NSString*))send;
- (void)chooseOthers;
- (void)stop;
@end

@protocol OpenArcFairPlayHost <NSObject>
- (instancetype)initWithSend:(void (^)(NSString*))send failure:(void (^)(void))failure;
@property(nonatomic) BOOL muted;
@property(nonatomic, weak) NSView* pageView;
- (void)receiveAudio:(NSString*)json;
- (void)receiveVideo:(NSString*)json data:(NSData*)data;
- (void)stop;
@end

static bool g_fairplay;
static NSArray<NSString*>* g_test_origins;
static void (*g_form)(oa_page_id, const char*, const char*, const char*);
static void (*g_media_failed)(oa_page_id, const char*, const char*, const char*, bool);

static NSString* MediaOrigin(NSString* url) {
  NSURLComponents* components = [NSURLComponents componentsWithString:url];
  if (!components.host.length || !components.scheme.length) {
    return nil;
  }
  components.user = nil;
  components.password = nil;
  components.path = @"";
  components.query = nil;
  components.fragment = nil;
  return components.string;
}

/// Reports one page's changes to the shell.
@interface OpenArcShellChromePageDelegate : NSObject <BrowserChromePageDelegate>
@property(nonatomic) oa_page_id pageID;
@property(nonatomic) BOOL muted;
@property(nonatomic) BOOL hidden;
@property(nonatomic, strong) id<OpenArcFairPlayHost> player;
@property(nonatomic, strong) id<OpenArcPasskeysHost> passkeys;
@property(nonatomic, copy) NSString* playerFrame;
@property(nonatomic, copy) NSString* playerOrigin;
- (void)stopPlayer;
/// The level security_changed reported last; -2 before the first.
@property(nonatomic) NSInteger reportedSecurityLevel;
@end

@implementation OpenArcShellChromePageDelegate

- (void)stopPlayer {
  self.playerFrame = nil;
  self.playerOrigin = nil;
  [self.player stop];
  self.player = nil;
}

- (void)dealloc {
  [_player stop];
  [_passkeys stop];
}

- (void)chromePage:(id)page
    didReceiveBridgeMessage:(NSString*)json
                    channel:(NSString*)channel
                       data:(NSData*)data
                    frameID:(NSString*)frameID
             frameURLString:(NSString*)url
                  mainFrame:(BOOL)mainFrame {
  if (!frameID.length || (self.pageID & kLadybirdPageTag)) {
    return;
  }
  if ([channel isEqualToString:@"forms"]) {
    if (g_form && json.length <= 32768 && url.length) {
      g_form(self.pageID, Text(frameID), Text(url), Text(json));
    }
    return;
  }
  if (!mainFrame) {
    return;
  }
  if ([channel isEqualToString:@"protectedMedia"] && g_media_failed) {
    NSDictionary* message = [NSJSONSerialization JSONObjectWithData:[json dataUsingEncoding:NSUTF8StringEncoding]
                                                           options:0 error:nil];
    if ([message isKindOfClass:NSDictionary.class] && [message[@"keySystem"] isKindOfClass:NSString.class] &&
        [message[@"reason"] isKindOfClass:NSString.class]) {
      g_media_failed(self.pageID, Text(url), Text(message[@"keySystem"]), Text(message[@"reason"]), false);
    }
    return;
  }
  if ([channel isEqualToString:@"passkeys"]) {
    // The browser's address of the frame names the site. Never take an origin from the script.
    NSString* site = MediaOrigin(url);
    if (!site) {
      return;
    }
    if (!self.passkeys) {
      self.passkeys = [[NSClassFromString(@"OpenArcPasskeys") alloc] init];
    }
    __weak id<BrowserChromePage> asking = page;
    NSView* view = asking.view;
    [self.passkeys receive:json
        address:url
        window:self.hidden ? nil : view.window
        keeps:^BOOL(NSString* relyingParty, NSArray<NSData*>* credentialIDs) {
          return [asking respondsToSelector:@selector(hasPasskeyForRelyingParty:credentialIDs:)] &&
                 [asking hasPasskeyForRelyingParty:relyingParty credentialIDs:credentialIDs];
        }
        offersOthers:^(BOOL offers) {
          if ([asking respondsToSelector:@selector(setOffersOtherPasskeys:)]) {
            asking.offersOtherPasskeys = offers;
          }
        }
        send:^(NSString* answer) {
          [asking deliverBridgeMessage:answer channel:channel frameID:frameID urlPrefix:site];
        }];
    return;
  }
  const BOOL audio = [channel isEqualToString:@"fairPlay"];
  if (!audio && ![channel isEqualToString:@"protectedVideo"]) {
    return;
  }
  // The committed main frame identifies the site. Never take an origin from the script.
  NSString* origin = MediaOrigin(url);
  if (audio ? ![origin isEqualToString:@"https://open.spotify.com"]
            : ![origin isEqualToString:@"https://www.netflix.com"] &&
                  ![origin isEqualToString:@"https://www.disneyplus.com"] && ![g_test_origins containsObject:origin]) {
    return;
  }
  __weak id<BrowserChromePage> weakPage = page;
  void (^send)(NSString*) = ^(NSString* event) {
    [weakPage deliverBridgeMessage:event channel:channel frameID:frameID urlPrefix:origin];
  };
  if (audio && [json isEqualToString:@"{\"op\":\"hello\"}"]) {
    send(g_fairplay ? @"{\"event\":\"config\",\"on\":true}" : @"{\"event\":\"config\",\"on\":false}");
    return;
  }
  if (!g_fairplay) {
    return;
  }
  if ([json isEqualToString:@"{\"op\":\"reset\"}"] || [json isEqualToString:@"{\"op\":\"stop\"}"]) {
    if ([self.playerFrame isEqualToString:frameID]) {
      [self stopPlayer];
    }
    return;
  }
  if (![self.playerFrame isEqualToString:frameID] || ![self.playerOrigin isEqualToString:origin]) {
    [self stopPlayer];
    self.playerFrame = frameID;
    self.playerOrigin = origin;
    __weak OpenArcShellChromePageDelegate* owner = self;
    id<OpenArcFairPlayHost> host = [NSClassFromString(@"OpenArcFairPlay") alloc];
    self.player = [host initWithSend:send failure:^{
      if (g_media_failed && [owner.playerFrame isEqualToString:frameID]) {
        g_media_failed(owner.pageID, Text(weakPage.urlString), "com.apple.fps", "playback", true);
      }
    }];
    self.player.muted = self.muted;
    self.player.pageView = self.hidden ? nil : weakPage.view;
  }
  if (audio) {
    [self.player receiveAudio:json];
  } else {
    [self.player receiveVideo:json data:data];
  }
}

/// A link the page opens elsewhere than itself: an Option-Command-click goes to a small window when the person set it
/// so (`browser.settings.littleWindowOptionCommandClick`), as the Mac app's tabs send it.
- (BOOL)chromePage:(id)page
     openURLString:(NSString*)urlString
       disposition:(NSInteger)disposition
       userGesture:(BOOL)userGesture {
  // Chromium's WindowOpenDisposition: 3 a foreground tab, 4 a background one, 6 a new window, which a Shift-click
  // asks for: it opens in Peek unless the person turned Peek off (`browser.settings.peekEnabled`).
  if (g_peek_link && userGesture && disposition == 6) {
    id enabled = [NSUserDefaults.standardUserDefaults objectForKey:@"browser.settings.peekEnabled"];
    if (![enabled respondsToSelector:@selector(boolValue)] || [enabled boolValue]) {
      g_peek_link(g_peek_link_context, self.pageID, Text(urlString));
      return YES;
    }
  }
  const NSEventModifierFlags flags = NSEvent.modifierFlags;
  if (g_small_window_link && userGesture && (disposition == 3 || disposition == 4) &&
      (flags & NSEventModifierFlagOption) && (flags & NSEventModifierFlagCommand) &&
      [NSUserDefaults.standardUserDefaults boolForKey:@"browser.settings.littleWindowOptionCommandClick"]) {
    g_small_window_link(g_small_window_link_context, Text(urlString));
    return YES;
  }
  return NO;
}

/// A link clicked in the page: in a pinned tab or a Favorite with the setting for links to other sites on, one to
/// another site opens in Peek and the tab keeps its page, as the Mac app's tabs do (`peeksNavigation`).
- (BOOL)chromePage:(id)page peeksLinkToURLString:(NSString*)urlString {
  if (!g_peeks_link || !g_peek_link) {
    return NO;
  }
  NSString* current = [page respondsToSelector:@selector(urlString)] ? [page urlString] : nil;
  if (!g_peeks_link(g_peeks_link_context, self.pageID, Text(current ?: @""), Text(urlString))) {
    return NO;
  }
  const oa_page_id pageID = self.pageID;
  NSString* link = [urlString copy];
  dispatch_async(dispatch_get_main_queue(), ^{
    g_peek_link(g_peek_link_context, pageID, Text(link));
  });
  return YES;
}

/// Whether the person chose a site for `scheme`'s links (`navigator.registerProtocolHandler`): the shell's list in
/// the app's defaults, `[{scheme, url, host}]`.
static BOOL OpenArcSiteHandlesScheme(NSString* scheme) {
  NSString* json = [NSUserDefaults.standardUserDefaults stringForKey:@"browser.settings.protocolHandlers"];
  NSData* data = [json dataUsingEncoding:NSUTF8StringEncoding];
  NSArray* handlers = data ? [NSJSONSerialization JSONObjectWithData:data options:0 error:nil] : nil;
  if (![handlers isKindOfClass:NSArray.class]) {
    return NO;
  }
  for (NSDictionary* handler in handlers) {
    if ([handler isKindOfClass:NSDictionary.class] && [handler[@"scheme"] isEqual:scheme]) {
      return YES;
    }
  }
  return NO;
}

/// An address a frame is about to load: a web sign-in's callback (`openarc-auth://callback?…`), a shared page's Add
/// to OpenArc link (`openarc://share/<id>`), a page's `registerProtocolHandler` call (`openarc://protocol-handler?…`)
/// and a link of a scheme the person chose a site for go to the shell, after Chrome cancelled the navigation to them.
- (BOOL)chromePage:(id)page handsOverURLString:(NSString*)urlString mainFrame:(BOOL)mainFrame {
  NSURLComponents* components = [NSURLComponents componentsWithString:urlString];
  NSString* scheme = components.scheme.lowercaseString;
  NSString* host = components.host.lowercaseString;
  if (!mainFrame && [scheme isEqualToString:@"openarc"] && [host isEqualToString:@"share"]) {
    return YES;
  }
  const BOOL shareLink = [scheme isEqualToString:@"openarc"] &&
                         ([host isEqualToString:@"share"] || [host isEqualToString:@"protocol-handler"]);
  const BOOL siteHandles = scheme.length > 0 && OpenArcSiteHandlesScheme(scheme);
  if (!g_sign_in_callback || !([scheme isEqualToString:@"openarc-auth"] || shareLink || siteHandles)) {
    return NO;
  }
  const oa_page_id pageID = self.pageID;
  NSString* callback = [urlString copy];
  dispatch_async(dispatch_get_main_queue(), ^{
    g_sign_in_callback(g_sign_in_callback_context, pageID, Text(callback));
  });
  return YES;
}

/// The page's context menu, laid out by the shell as the Mac app lays out its tabs' menus (`PageContextMenuItems`):
/// nil, Chrome's own menu, without the shell's layout or when its answer does not read.
- (nullable NSArray<NSDictionary<NSString*, id>*>*)chromePage:(id)page
                                  contextMenuItemsForContext:(NSDictionary<NSString*, id>*)context
                                                 chromeItems:(NSArray<NSDictionary<NSString*, id>*>*)chromeItems {
  if (!g_context_menu_items) {
    return nil;
  }
  NSData* contextJSON = [NSJSONSerialization isValidJSONObject:context]
                            ? [NSJSONSerialization dataWithJSONObject:context options:0 error:nil]
                            : nil;
  NSData* itemsJSON = [NSJSONSerialization isValidJSONObject:chromeItems]
                          ? [NSJSONSerialization dataWithJSONObject:chromeItems options:0 error:nil]
                          : nil;
  NSString* contextText = contextJSON ? [[NSString alloc] initWithData:contextJSON encoding:NSUTF8StringEncoding] : @"{}";
  NSString* itemsText = itemsJSON ? [[NSString alloc] initWithData:itemsJSON encoding:NSUTF8StringEncoding] : @"[]";
  char* answer = g_context_menu_items(g_context_menu_context, self.pageID, Text(contextText), Text(itemsText));
  if (!answer) {
    return nil;
  }
  NSData* data = [NSData dataWithBytes:answer length:strlen(answer)];
  if (g_context_menu_free) {
    g_context_menu_free(answer);
  }
  id items = [NSJSONSerialization JSONObjectWithData:data options:0 error:nil];
  return [items isKindOfClass:NSArray.class] && [items count] > 0 ? BrowserPageMenuForHistory(page, items) : nil;
}

- (void)chromePage:(id)page performContextMenuCommand:(NSString*)command {
  if (!g_context_menu_command) {
    return;
  }
  // After the menu's own event loop has ended.
  const oa_page_id pageID = self.pageID;
  NSString* chosen = [command copy];
  dispatch_async(dispatch_get_main_queue(), ^{
    g_context_menu_command(g_context_menu_context, pageID, Text(chosen));
  });
}

- (void)webKitPageDidChangeSecurityState:(id)page {
  [self reportSecurity:page];
}

- (void)reportSecurity:(id<BrowserPeerPage>)page {
  const NSInteger level = [(id)page respondsToSelector:@selector(securityLevel)] ? page.securityLevel : -1;
  if (level == self.reportedSecurityLevel || !g_callbacks.security_changed) {
    return;
  }
  self.reportedSecurityLevel = level;
  g_callbacks.security_changed(g_callbacks.context, self.pageID, Text(page.urlString), static_cast<int>(level));
}

- (void)reportLoading:(id<BrowserPeerPage>)page {
  [self reportSecurity:page];
  if (g_callbacks.loading_changed) {
    g_callbacks.loading_changed(g_callbacks.context, self.pageID, page.isLoading, PeerPageCanGoBack(page),
                                page.canGoForward);
  }
}

- (void)webKitPageDidChangeTitle:(id)page {
  if (g_callbacks.title_changed) {
    g_callbacks.title_changed(g_callbacks.context, self.pageID, Text([page title]));
  }
}

- (void)webKitPageDidChangeURL:(id)page {
  if (self.player && ![self.playerOrigin isEqualToString:MediaOrigin([page urlString])]) {
    [self stopPlayer];
  }
  // The shell clears the old verdict when the address changes.
  self.reportedSecurityLevel = -2;
  if (g_callbacks.address_changed) {
    g_callbacks.address_changed(g_callbacks.context, self.pageID, Text([page urlString]));
  }
  [self reportLoading:page];
}

- (void)webKitPageDidChangeLoading:(id)page {
  [self reportLoading:page];
}

- (void)webKitPageDidChangeNavigationState:(id)page {
  [self reportLoading:page];
}

- (void)webKitPage:(id)page didChangeFaviconURLString:(NSString*)urlString {
  if (g_callbacks.favicon_changed) {
    g_callbacks.favicon_changed(g_callbacks.context, self.pageID, Text(urlString));
  }
}

- (void)webKitPage:(id)page openURLStringInNewTab:(NSString*)urlString inBackground:(BOOL)inBackground {
  if (g_callbacks.open_requested) {
    g_callbacks.open_requested(g_callbacks.context, self.pageID, Text(urlString), !inBackground);
  }
}

- (void)chromePageDidCancelClose:(id)page {
  if (g_callbacks.close_kept) {
    g_callbacks.close_kept(g_callbacks.context, self.pageID);
  }
}

- (void)webKitPageDidRequestClose:(id)page {
  oa_page_id page_id = self.pageID;
  CancelDisplayRequests(page_id);
  [page close];
  [g_pages removeObjectForKey:@(page_id)];
  [g_delegates removeObjectForKey:@(page_id)];
  if (g_callbacks.page_closed) {
    g_callbacks.page_closed(g_callbacks.context, page_id);
  }
}

- (void)webKitPage:(id)page
    didChangeMediaAudible:(BOOL)audible
                  playing:(BOOL)playing
                   paused:(BOOL)paused
                    video:(BOOL)video
                    title:(NSString*)title {
  if (g_callbacks.audible_changed) {
    g_callbacks.audible_changed(g_callbacks.context, self.pageID, audible);
  }
  if (g_callbacks.media_changed) {
    g_callbacks.media_changed(g_callbacks.context, self.pageID, audible, playing, paused, video, Text(title));
  }
}

- (void)chromePage:(id)page didChangePictureInPicture:(BOOL)active {
  if (g_callbacks.picture_in_picture_changed) {
    g_callbacks.picture_in_picture_changed(g_callbacks.context, self.pageID, active);
  }
}

- (void)webKitPage:(id)page didChangeFullscreen:(BOOL)fullscreen {
  if (g_callbacks.fullscreen_changed) {
    g_callbacks.fullscreen_changed(g_callbacks.context, self.pageID, fullscreen);
  }
}

- (void)webKitPage:(id)page didChangeCaptureVideo:(BOOL)video audio:(BOOL)audio {
  if (g_callbacks.capture_changed) {
    g_callbacks.capture_changed(g_callbacks.context, self.pageID, video, audio);
  }
}

- (void)webKitPage:(id)page didFindMatch:(BOOL)found {
}

- (BOOL)chromePage:(id)page extensionPanel:(NSString*)url open:(BOOL)open contextual:(BOOL)contextual {
  return g_callbacks.extension_panel &&
         g_callbacks.extension_panel(g_callbacks.context, self.pageID, Text(url), open, contextual);
}

- (void)chromePage:(id)page showActionPopup:(NSString*)url completion:(void (^)(BOOL))completion {
  if (!g_callbacks.action_popup) {
    completion(NO);
    return;
  }
  if (!g_popup_replies) {
    g_popup_replies = [NSMutableDictionary dictionary];
  }
  const uint64_t request = ++g_next_popup;
  g_popup_replies[@(request)] = [completion copy];
  dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 5 * NSEC_PER_SEC), dispatch_get_main_queue(), ^{
    FinishPopup(request, NO);
  });
  g_callbacks.action_popup(g_callbacks.context, self.pageID, Text(url), request);
}

- (void)webKitPageDidBecomeFocused:(id)page {
  if (g_callbacks.page_focused) {
    g_callbacks.page_focused(g_callbacks.context, self.pageID);
  }
}

- (void)chromePage:(id)page didOpenPage:(id<BrowserPeerPage>)opened inBackground:(BOOL)inBackground {
  if (![opened conformsToProtocol:@protocol(BrowserChromePage)]) {
    return;
  }
  // A page Ladybird opened is Ladybird's.
  const oa_page_id page_id = Register((id<BrowserChromePage>)opened, self.pageID & kLadybirdPageTag);
  if (g_callbacks.page_opened) {
    g_callbacks.page_opened(g_callbacks.context, self.pageID, page_id, Text(opened.urlString), !inBackground);
  }
}

- (void)chromePage:(id)page
    didFindMatches:(NSInteger)matchCount
     activeOrdinal:(NSInteger)activeMatchOrdinal
       finalUpdate:(BOOL)finalUpdate {
  if (g_callbacks.find_result) {
    g_callbacks.find_result(g_callbacks.context, self.pageID, matchCount, activeMatchOrdinal, finalUpdate);
  }
}

- (void)chromePage:(id)page didChangeStatus:(NSString*)status {
  if (g_callbacks.status_changed) {
    g_callbacks.status_changed(g_callbacks.context, self.pageID, Text(status));
  }
}

static void AddDocumentScript(void* list, const char* script) {
  NSString* text = script ? [NSString stringWithUTF8String:script] : nil;
  if (text.length > 0) {
    [(__bridge NSMutableArray<NSString*>*)list addObject:text];
  }
}

// A frame's new document starts: the shell's scripts for it (a site's Boost) run in the page's own world, as the
// Mac app's tabs give them.
- (NSArray<NSString*>*)chromePage:(id)page
    scriptsForDocumentInFrameWithURLString:(NSString*)frameURLString
                         documentURLString:(NSString*)documentURLString
                                 mainFrame:(BOOL)mainFrame {
  NSMutableArray<NSString*>* scripts = [NSMutableArray array];
  if (g_callbacks.document_scripts) {
    g_callbacks.document_scripts(g_callbacks.context, self.pageID, Text(frameURLString), Text(documentURLString),
                                 mainFrame, AddDocumentScript, (__bridge void*)scripts);
  }
  return scripts;
}

- (void)chromePageDidChooseOtherPasskeys:(id)page {
  [self.passkeys chooseOthers];
}

- (void)chromePage:(id)page renderProcessTerminatedWithErrorCode:(NSInteger)errorCode {
  [self stopPlayer];
  [self.passkeys stop];
  if (g_callbacks.render_process_gone) {
    g_callbacks.render_process_gone(g_callbacks.context, self.pageID, (int)errorCode);
  }
}

- (BOOL)chromePage:(id)page handleKeyEvent:(NSEvent*)event unhandled:(BOOL)unhandled {
  // Escape takes a page out of fullscreen before the page sees it, as in the Mac app's tabs. GPUI keeps the window's
  // shortcuts from the page before it sees them; what the page leaves goes to the main menu, whose items are GPUI's.
  constexpr unsigned short kEscapeKeyCode = 53;
  id<BrowserPeerPage> peer = page;
  if (!unhandled && event.keyCode == kEscapeKeyCode && peer.isFullscreen) {
    [peer exitFullscreen];
    return YES;
  }
  if (g_callbacks.key_offered && event.type == NSEventTypeKeyDown && !event.isARepeat) {
    g_callbacks.key_offered(g_callbacks.context, self.pageID, event.keyCode,
                            Text(event.charactersIgnoringModifiers.lowercaseString),
                            (uint64_t)event.modifierFlags, unhandled);
  }
  return NO;
}

- (void)chromePage:(id)page didUpdateDownload:(NSDictionary<NSString*, id>*)info {
  ReportDownload(self.pageID, info);
}

static void ReportDownload(oa_page_id page, NSDictionary<NSString*, id>* info) {
  if (!g_callbacks.download_updated) {
    return;
  }
  // The layers name Chrome's downloads "chrome-<id>" and Ladybird's "ladybird-<id>".
  NSString* identifier = [info[@"id"] description];
  uint32_t download_id = 0;
  if ([identifier hasPrefix:@"chrome-"]) {
    download_id = (uint32_t)[identifier substringFromIndex:7].longLongValue & ~kLadybirdDownloadTag;
  } else if ([identifier hasPrefix:@"ladybird-"]) {
    download_id = ((uint32_t)[identifier substringFromIndex:9].longLongValue & ~kLadybirdDownloadTag) |
                  kLadybirdDownloadTag;
  } else {
    return;
  }
  NSString* state = info[@"state"];
  int raw = [state isEqualToString:@"completed"]     ? 1
            : [state isEqualToString:@"canceled"]    ? 2
            : [state isEqualToString:@"interrupted"] ? 3
            : [info[@"harmful"] boolValue]           ? ([info[@"insecure"] boolValue] ? 6 : 5)
            : [info[@"insecure"] boolValue]          ? 4
                                                     : 0;
  g_callbacks.download_updated(g_callbacks.context, page, download_id, Text(info[@"fileName"]),
                               Text(info[@"url"]), Text(info[@"fullPath"]), [info[@"receivedBytes"] longLongValue],
                               [info[@"totalBytes"] longLongValue], [info[@"currentSpeed"] longLongValue], raw,
                               info[@"profilePath"] ? Text(info[@"profilePath"]) : nullptr);
}

- (BrowserPrivateDownloadHandler)privateDownloadHandler {
  const oa_page_id source = self.pageID;
  return ^(NSDictionary<NSString*, id>* info) {
    ReportDownload(source, info);
  };
}

- (BOOL)chromePage:(id)page
    requestSitePermissionPrompt:(uint64_t)promptID
                         origin:(NSString*)origin
                          kinds:(NSArray<NSString*>*)kinds
                       decision:(void (^)(NSNumber* _Nullable allowed))decision {
  if (!g_callbacks.permission_requested) {
    return NO;
  }
  if (!g_permission_decisions) {
    g_permission_decisions = [NSMutableDictionary dictionary];
  }
  const uint64_t prompt = promptID | (self.pageID & kLadybirdPageTag);
  g_permission_decisions[@(prompt)] = [decision copy];
  g_callbacks.permission_requested(g_callbacks.context, self.pageID, prompt, Text(origin),
                                   Text([kinds componentsJoinedByString:@","]));
  return YES;
}

- (void)chromePage:(id)page didFindPasswordFormInFrame:(NSString*)frameID urlString:(NSString*)urlString {
  if (g_callbacks.password_form_found) {
    g_callbacks.password_form_found(g_callbacks.context, self.pageID, Text(frameID), Text(urlString));
  }
}

- (void)chromePage:(id)page
    didSubmitPasswordWithURLString:(NSString*)urlString
                          username:(NSString*)username
                          password:(NSString*)password {
  if (g_callbacks.password_submitted) {
    g_callbacks.password_submitted(g_callbacks.context, self.pageID, Text(urlString), Text(username), Text(password));
  }
}

/// The side the shell docks Developer Tools at (`browser.devtools.dockSide`, as `devtools_dock.rs` reads it); docked
/// tools show their own close button.
- (NSInteger)chromePageDevToolsDockSide:(id)page {
  return [[NSUserDefaults.standardUserDefaults objectForKey:@"browser.devtools.dockSide"] integerValue];
}

/// The tools' window, before it first shows: it comes on screen invisible, as a child of the page's window, and
/// shows once the shell has docked it and laid it out beside the page.
- (void)chromePage:(id)page willShowDevToolsWindow:(NSWindow*)window {
  NSWindow* parent = ((id<BrowserPeerPage>)page).view.window;
  if (!g_devtools_shown || !parent || window.parentWindow || [self chromePageDevToolsDockSide:page] == 3) {
    return;
  }
  window.alphaValue = 0;
  // In place at once, without the zoom a new window shows with.
  window.animationBehavior = NSWindowAnimationBehaviorNone;
  [parent addChildWindow:window ordered:NSWindowAbove];
  g_devtools_shown(g_devtools_context, self.pageID, (__bridge void*)window);
}

- (void)chromePage:(id)page
    requestScreenShareForOrigin:(NSString*)origin
                     completion:(void (^)(NSString* _Nullable mediaID))completion {
  if (!g_display_media_requested) {
    completion(nil);
    return;
  }
  if (!g_display_media_completions) {
    g_display_media_completions = [NSMutableDictionary dictionary];
    g_display_media_owners = [NSMutableDictionary dictionary];
  }
  const uint64_t request = g_next_display_media_request++;
  g_display_media_completions[@(request)] = [completion copy];
  g_display_media_owners[@(request)] = @(self.pageID);
  g_display_media_requested(g_display_share_context, self.pageID, request, Text(origin));
}

- (void)chromePage:(id)page didShareTab:(nullable id)sharedPage {
  if (!g_tab_share_changed) {
    return;
  }
  oa_page_id shared = 0;
  if (sharedPage) {
    for (NSNumber* key in g_pages) {
      if (g_pages[key] == sharedPage) {
        shared = key.unsignedLongLongValue;
        break;
      }
    }
  }
  g_tab_share_changed(g_display_share_context, self.pageID, shared);
}

- (void)chromePage:(id)page didWithdrawSitePermissionPrompt:(uint64_t)promptID {
  const uint64_t prompt = promptID | (self.pageID & kLadybirdPageTag);
  if (!g_permission_decisions[@(prompt)]) {
    return;
  }
  [g_permission_decisions removeObjectForKey:@(prompt)];
  if (g_callbacks.permission_withdrawn) {
    g_callbacks.permission_withdrawn(g_callbacks.context, self.pageID, prompt);
  }
}

@end

static OpenArcShellChromePageDelegate* NewDelegate(oa_page_id page_id) {
  OpenArcShellChromePageDelegate* delegate = [OpenArcShellChromePageDelegate new];
  delegate.pageID = page_id;
  delegate.reportedSecurityLevel = -2;
  // The page holds its delegate weakly.
  g_delegates[@(page_id)] = delegate;
  return delegate;
}

static oa_page_id Register(id<BrowserChromePage> page, oa_page_id tag) {
  const oa_page_id page_id = NextPageID(tag);
  page.delegate = NewDelegate(page_id);
  g_pages[@(page_id)] = page;
  return page_id;
}

static id<BrowserChromePage> Page(oa_page_id page) {
  return g_pages[@(page)];
}

static void Embed(id<BrowserChromePage> page, void* parent) {
  NSView* container = (__bridge NSView*)parent;
  NSView* view = page.view;
  [view removeFromSuperview];
  view.frame = container.bounds;
  view.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
  [container addSubview:view];
}

extern "C" {

bool oa_chrome_follow_battery(bool enabled, void (*changed)(bool)) {
  Class<BrowserChromeEngine> engine = Engine();
  Class saver = NSClassFromString(@"BrowserShellBatterySaver");
  if (![(Class)engine respondsToSelector:@selector(setBatterySaverActive:)] ||
      ![saver respondsToSelector:@selector(startWithEnabled:apply:)]) {
    return false;
  }
  g_battery_saver = (Class<OpenArcBatterySaver>)saver;
  [g_battery_saver startWithEnabled:enabled apply:^(BOOL active) {
    [engine setBatterySaverActive:active];
    if (g_battery_saver) {
      changed(active);
    }
  }];
  return true;
}

void oa_chrome_enable_battery_saver(bool enabled) {
  [g_battery_saver setEnabled:enabled];
}

void oa_chrome_set_small_window_link(void (*handler)(void* context, const char* url), void* context) {
  g_small_window_link = handler;
  g_small_window_link_context = context;
}

void oa_chrome_set_devtools_shown(void (*shown)(void* context, oa_page_id page, void* window), void* context) {
  g_devtools_shown = shown;
  g_devtools_context = context;
}

void oa_chrome_set_devtools_dock_side(int side) {
  Class<BrowserChromeEngine> engine = Engine();
  if ([engine respondsToSelector:@selector(setDevToolsDockSide:)]) {
    [engine setDevToolsDockSide:side];
  }
}

void oa_chrome_set_peek_link(void (*handler)(void* context, oa_page_id page, const char* url), void* context) {
  g_peek_link = handler;
  g_peek_link_context = context;
}

void oa_chrome_set_peeks_link(bool (*handler)(void* context, oa_page_id page, const char* from, const char* url),
                               void* context) {
  g_peeks_link = handler;
  g_peeks_link_context = context;
}

void oa_chrome_set_sign_in_callback(void (*handler)(void* context, oa_page_id page, const char* url), void* context) {
  g_sign_in_callback = handler;
  g_sign_in_callback_context = context;
}

void oa_chrome_set_context_menu(char* (*items)(void* context, oa_page_id page, const char* menu_context,
                                               const char* chrome_items),
                                void (*free_items)(char* items),
                                void (*command)(void* context, oa_page_id page, const char* command),
                                void* context) {
  g_context_menu_items = items;
  g_context_menu_free = free_items;
  g_context_menu_command = command;
  g_context_menu_context = context;
}

/// The person's first language in that language ("English", "Deutsch"), as the Mac app's Translate item names it.
const char* oa_chrome_translate_language_name(void) {
  static NSString* name;
  NSString* identifier = NSLocale.preferredLanguages.firstObject ?: @"en";
  NSString* code = [NSLocale localeWithLocaleIdentifier:identifier].languageCode ?: @"en";
  name = [[NSLocale localeWithLocaleIdentifier:code] localizedStringForLanguageCode:code] ?: code;
  return Text(name);
}

/// The engine's framework, once loaded: its extension functions are looked up in it.
static void* g_framework = nullptr;

bool oa_chrome_load(const char* framework_binary) {
  // Loaded for the whole process: Chrome's framework never unloads.
  void* handle = dlopen(framework_binary, RTLD_LAZY | RTLD_LOCAL | RTLD_FIRST);
  g_framework = handle;
  if (!handle) {
    NSLog(@"OpenArc: the Chrome engine did not load: %s", dlerror());
    return false;
  }
  g_main = reinterpret_cast<BrowserChromeEngineMainFunction>(dlsym(handle, "OpenArcChromeEngineMain"));
  g_pages = [NSMutableDictionary dictionary];
  g_delegates = [NSMutableDictionary dictionary];
  return g_main != nullptr;
}

/// Where downloads go, as the Mac app's `BrowserDownloadLocation`: the folder chosen in Settings while it exists,
/// else the user's Downloads folder.
static NSString* DownloadDirectory(bool defaultOnly) {
  if (defaultOnly) {
    Class<OpenArcDownloadLocationBridge> location =
        (Class<OpenArcDownloadLocationBridge>)NSClassFromString(@"BrowserDownloadLocation");
    if ([(Class)location respondsToSelector:@selector(directoryForProfilePath:)]) {
      return [location directoryForProfilePath:@"Default"];
    }
  }
  NSString* key = defaultOnly ? @"browser.settings.downloadDirectoryPath" : @"browser.session.downloadDirectory";
  NSString* custom = [NSUserDefaults.standardUserDefaults stringForKey:key];
  BOOL isDirectory = NO;
  if (custom.length && [NSFileManager.defaultManager fileExistsAtPath:custom isDirectory:&isDirectory] && isDirectory) {
    return custom;
  }
  NSURL* downloads = [NSFileManager.defaultManager URLsForDirectory:NSDownloadsDirectory
                                                          inDomains:NSUserDomainMask].firstObject;
  return downloads.path ?: NSTemporaryDirectory();
}

/// Downloads go to the folder chosen in Settings, also after it changes, as the Mac app tells the engine: Chrome's, or
/// Ladybird's (an engine built before takes the Downloads folder).
static void FollowDownloadDirectory(Class engine, bool defaultOnly = false) {
  if (![engine respondsToSelector:@selector(setDownloadDirectory:)]) {
    return;
  }
  __block NSString* directory = DownloadDirectory(defaultOnly);
  [engine setDownloadDirectory:directory];
  [NSNotificationCenter.defaultCenter addObserverForName:NSUserDefaultsDidChangeNotification
                                                  object:nil
                                                   queue:NSOperationQueue.mainQueue
                                              usingBlock:^(NSNotification*) {
                                                NSString* current = DownloadDirectory(defaultOnly);
                                                if (![current isEqualToString:directory]) {
                                                  directory = current;
                                                  [engine setDownloadDirectory:current];
                                                }
                                              }];
}

/// The shell's built-in blocker: true when a page's request should not load.
typedef bool (*oa_request_filter)(void* context,
                                  const char* url,
                                  const char* source_url,
                                  const char* document_url,
                                  int64_t resource_type,
                                  const char* profile);
static oa_request_filter g_request_filter;
static void* g_request_filter_context;

/// Sets the blocker every page's requests go past, as the Mac app's (`setRequestFilter:`); called before
/// oa_chrome_main. `source_url` is NULL for a frame that is not on the web; `resource_type` numbers resources as
/// CEF's `cef_resource_type_t` does.
void oa_chrome_set_request_filter(oa_request_filter filter, void* context) {
  g_request_filter = filter;
  g_request_filter_context = context;
}

/// Hands the blocker to the engine before it starts; an engine built before the blocker blocks nothing.
static void InstallRequestFilter(void) {
  Class<BrowserChromeEngine> engine = Engine();
  if (!g_request_filter) {
    return;
  }
  oa_request_filter filter = g_request_filter;
  void* context = g_request_filter_context;
  if ([(Class)engine respondsToSelector:@selector(setProfileRequestFilter:)]) {
    [engine setProfileRequestFilter:^BOOL(NSString* url, NSString* source, NSString* document,
                                         NSInteger type, NSString* profile) {
      return filter(context, Text(url), source ? Text(source) : NULL, Text(document), type,
                    profile ? Text(profile) : NULL);
    }];
    return;
  }
  if (![(Class)engine respondsToSelector:@selector(setRequestFilter:)]) {
    return;
  }
  [engine setRequestFilter:^BOOL(NSString* urlString, NSString* sourceURLString, NSString* documentURLString,
                                 NSInteger resourceType) {
    return filter(context, Text(urlString), sourceURLString ? Text(sourceURLString) : NULL, Text(documentURLString),
                  resourceType, NULL);
  }];
}

/// Reports pages to the shell where Chrome's framework does not run the process (WebKit does), for Ladybird's
/// pages, which this layer drives.
void oa_chrome_set_callbacks(const oa_chrome_callbacks* callbacks) {
  g_callbacks = *callbacks;
  if (!g_pages) {
    g_pages = [NSMutableDictionary dictionary];
    g_delegates = [NSMutableDictionary dictionary];
  }
}

/// The shell's pages for Ladybird's other `openarc://` addresses (oa_chrome_set_ladybird_scheme_pages): the provider
/// calls `answer` with the page's status and HTML, or not at all when the shell took the address itself.
typedef void (*oa_scheme_page_answer)(void* slot, int status, const char* html);
static void (*g_scheme_pages)(void* context, const char* url, oa_scheme_page_answer answer, void* slot);
static void* g_scheme_pages_context;

void oa_chrome_set_ladybird_scheme_pages(void (*provider)(void* context,
                                                          const char* url,
                                                          oa_scheme_page_answer answer,
                                                          void* slot),
                                         void* context) {
  g_scheme_pages = provider;
  g_scheme_pages_context = context;
}

struct SchemePageSlot {
  bool answered = false;
  int status = 200;
  NSString* html = nil;
};

static void AnswerSchemePage(void* slot, int status, const char* html) {
  auto* page = static_cast<SchemePageSlot*>(slot);
  page->answered = true;
  page->status = status;
  page->html = html ? [NSString stringWithUTF8String:html] : @"";
}

/// Ladybird's internal pages, including the passwords page's Open Settings link.
static NSString* LadybirdSchemePage(NSString* urlString, NSInteger* statusCode) {
  NSURLComponents* components = [NSURLComponents componentsWithString:urlString];
  if ([components.host.lowercaseString isEqualToString:@"share"]) {
    // Only a page delegate can identify the source of this link.
    return nil;
  }
  if (g_scheme_pages) {
    SchemePageSlot slot;
    g_scheme_pages(g_scheme_pages_context, Text(urlString), AnswerSchemePage, &slot);
    if (!slot.answered) {
      return nil;
    }
    *statusCode = slot.status;
    return slot.html;
  }
  *statusCode = 404;
  return @"<!doctype html><meta charset=utf-8><title>Not Available in Ladybird</title>"
         @"<body style=\"font:15px -apple-system;margin:48px;color:#555\">This page is not available in Ladybird.";
}

/// The shell's pages for the Chrome engine's `openarc://` addresses (oa_chrome_set_scheme_pages), by host: an Easel's or
/// a note's empty page, which the window draws over, as the Mac app's `BrowserChromeEngineMain.mm` serves them.
static void (*g_chrome_scheme_pages)(void* context, const char* host, oa_scheme_page_answer answer, void* slot);
static void* g_chrome_scheme_pages_context;

void oa_chrome_set_scheme_pages(void (*provider)(void* context,
                                                 const char* host,
                                                 oa_scheme_page_answer answer,
                                                 void* slot),
                                void* context) {
  g_chrome_scheme_pages = provider;
  g_chrome_scheme_pages_context = context;
}

/// Hands the shell's internal pages to the engine before it starts.
static void InstallSchemePages(void) {
  Class<BrowserChromeEngine> engine = Engine();
  if (!g_chrome_scheme_pages || ![(Class)engine respondsToSelector:@selector(setSchemePageProvider:)]) {
    return;
  }
  [engine setSchemePageProvider:^NSString*(NSString* urlString, NSInteger* statusCode) {
    NSString* host = [NSURLComponents componentsWithString:urlString].host.lowercaseString ?: @"";
    if ([host isEqualToString:@"share"]) {
      // Only a page delegate can identify the source of this link.
      return nil;
    }
    SchemePageSlot slot;
    g_chrome_scheme_pages(g_chrome_scheme_pages_context, Text(host), AnswerSchemePage, &slot);
    if (!slot.answered) {
      return nil;
    }
    *statusCode = slot.status;
    return slot.html;
  }];
}

static void ObserveProfileDownloads(NSString* name, NSString* prefix) {
  [NSNotificationCenter.defaultCenter addObserverForName:name
                                                 object:nil
                                                  queue:nil
                                             usingBlock:^(NSNotification* note) {
                                               NSString* path = note.userInfo[@"profilePath"];
                                               if (path.length && [path isEqual:note.object] &&
                                                   [note.userInfo[@"id"] hasPrefix:prefix]) {
                                                 ReportDownload(0, note.userInfo);
                                               }
                                             }];
}

/// Starts Ladybird inside this process, beside the engine that runs it, sharing its run loop, as the Mac app's
/// BrowserLoadLadybirdEngine does: loads `framework_binary` (`OpenArc Ladybird.framework`'s) and calls its
/// OpenArcLadybirdEngineStart with `argv` (Ladybird's own switches) and its profile folder `data_path`. True when Ladybird
/// runs, already or now. Its libraries never unload.
bool oa_ladybird_start(const char* framework_binary, const char* data_path, int argc, const char** argv) {
  if (g_ladybird_running) {
    return true;
  }
  void* handle = dlopen(framework_binary, RTLD_LAZY | RTLD_LOCAL | RTLD_FIRST);
  if (!handle) {
    NSLog(@"OpenArc: the Ladybird engine did not load: %s", dlerror());
    return false;
  }
  using Start = int (*)(int, const char**, const char*);
  auto start = reinterpret_cast<Start>(dlsym(handle, "OpenArcLadybirdEngineStart"));
  if (!start) {
    NSLog(@"OpenArc: this Ladybird engine starts only at launch");
    return false;
  }
  [NSFileManager.defaultManager createDirectoryAtPath:@(data_path)
                          withIntermediateDirectories:YES
                                           attributes:nil
                                                error:nil];
  // The class methods answer before the application starts; the scheme pages must be there for the first page.
  g_ladybird_running = true;
  [LadybirdEngine() setSchemePageProvider:^NSString*(NSString* urlString, NSInteger* statusCode) {
    return LadybirdSchemePage(urlString, statusCode);
  }];
  if (start(argc, argv, data_path) != 0) {
    g_ladybird_running = false;
    return false;
  }
  if (!g_pages) {
    g_pages = [NSMutableDictionary dictionary];
    g_delegates = [NSMutableDictionary dictionary];
  }
  // Ladybird has one persistent store. It belongs to Default even when another Space is in front.
  ObserveProfileDownloads(@"OpenArcLadybirdProfileDownload", @"ladybird-");
  FollowDownloadDirectory(LadybirdEngine(), true);
  return true;
}

/// The built-in blocker on Ladybird's pages: Ladybird's own blocker takes the text of each list turned on, under its
/// kind ("ads", "trackers", "cookieBanners"), and the sites where nothing blocks. Nothing before Ladybird starts.
void oa_ladybird_set_content_blocker(const char* const* kinds,
                                     const char* const* texts,
                                     size_t count,
                                     const char* const* sites,
                                     size_t site_count) {
  Class<BrowserLadybirdEngine> engine = LadybirdEngine();
  if (![(Class)engine respondsToSelector:@selector(setContentBlockerLists:disabledSites:)]) {
    return;
  }
  NSMutableDictionary<NSString*, NSString*>* lists = [NSMutableDictionary dictionary];
  for (size_t i = 0; i < count; ++i) {
    NSString* text = texts[i] ? [NSString stringWithUTF8String:texts[i]] : nil;
    if (kinds[i] && text) {
      lists[@(kinds[i])] = text;
    }
  }
  NSMutableArray<NSString*>* allowed = [NSMutableArray array];
  for (size_t i = 0; i < site_count; ++i) {
    if (sites[i]) {
      [allowed addObject:@(sites[i])];
    }
  }
  [engine setContentBlockerLists:lists disabledSites:allowed];
}

// Once started, always end the trace, even if the window disappears in the meantime.
void oa_chrome_record_trace(int seconds, const char* note, const char* test_directory,
                            void (*done)(void*, bool), void* context) {
  Class<BrowserChromeEngine> engine = Engine();
  NSFileManager* files = NSFileManager.defaultManager;
  NSURL* directory = test_directory ? [NSURL fileURLWithPath:@(test_directory) isDirectory:YES]
                                   : [files URLsForDirectory:NSDownloadsDirectory inDomains:NSUserDomainMask].firstObject;
  NSString* categories = @"toplevel,benchmark,blink,cc,gpu,renderer.scheduler,v8,viz,disabled-by-default-devtools.timeline";
  if (!directory || ![(Class)engine respondsToSelector:@selector(beginTracingWithCategories:)] ||
      ![(Class)engine respondsToSelector:@selector(endTracingToPath:completion:)] ||
      ![engine beginTracingWithCategories:categories]) {
    done(context, false);
    return;
  }
  NSString* issue = @(note ?: "");
  BOOL reveal = test_directory == nullptr;
  dispatch_after(dispatch_time(DISPATCH_TIME_NOW, (int64_t)seconds * NSEC_PER_SEC), dispatch_get_main_queue(), ^{
    NSDateFormatter* format = [NSDateFormatter new];
    format.locale = [NSLocale localeWithLocaleIdentifier:@"en_US_POSIX"];
    format.dateFormat = @"yyyy-MM-dd HH.mm.ss";
    NSString* name = [@"OpenArc Trace " stringByAppendingString:[format stringFromDate:NSDate.date]];
    NSURL* base = [directory URLByAppendingPathComponent:name];
    NSURL* trace = [base URLByAppendingPathExtension:@"json"];
    if (![engine endTracingToPath:trace.path completion:^{
      BOOL saved = [files fileExistsAtPath:trace.path];
      if (saved && issue.length) {
        saved = [issue writeToURL:[base URLByAppendingPathExtension:@"txt"] atomically:YES
                         encoding:NSUTF8StringEncoding error:nil];
      }
      if (saved && reveal) {
        [NSWorkspace.sharedWorkspace activateFileViewerSelectingURLs:@[ trace ]];
      }
      done(context, saved);
    }]) {
      done(context, false);
    }
  });
}

void oa_chrome_set_form_handler(void (*handler)(oa_page_id, const char*, const char*, const char*)) {
  g_form = handler;
}

void oa_chrome_fill_form(oa_page_id page, const char* frame, const char* url, const char* json) {
  id<BrowserChromePage> target = g_pages[@(page)];
  if ([target respondsToSelector:@selector(deliverBridgeMessage:channel:frameID:urlPrefix:)] &&
      frame && *frame && url && *url && json) {
    [target deliverBridgeMessage:@(json) channel:@"forms" frameID:@(frame) urlPrefix:@(url)];
  }
}

void oa_chrome_set_media_failure(void (*handler)(oa_page_id, const char*, const char*, const char*, bool)) {
  g_media_failed = handler;
}

// Only called after loading Chrome, or for a settings change while Chrome is running.
void oa_chrome_set_fairplay(bool enabled) {
  Class<BrowserChromeEngine> engine = Engine();
  if (![(Class)engine respondsToSelector:@selector(setProtectedVideoBridge:testOrigins:safariUserAgent:)]) {
    return;
  }
  g_fairplay = enabled && NSClassFromString(@"OpenArcFairPlay");
  if (!g_fairplay) {
    for (OpenArcShellChromePageDelegate* delegate in g_delegates.allValues) {
      [delegate stopPlayer];
    }
  }
  g_test_origins = [NSUserDefaults.standardUserDefaults
      stringArrayForKey:@(shared::kProtectedVideoTestOriginsPreference)] ?: @[];
  [engine setProtectedVideoBridge:g_fairplay testOrigins:g_test_origins
                safariUserAgent:@(shared::SafariUserAgent().c_str())];
}

static Class<OpenArcPasskeysHost> PasskeysHost(void) {
  return (Class<OpenArcPasskeysHost>)NSClassFromString(@"OpenArcPasskeys");
}

/// Whether passkeys can go through Google Chrome (docs/passkeys.md): the engine hands them over, and Chrome is there.
bool oa_chrome_offers_passkeys() {
  return [(Class)Engine() respondsToSelector:@selector(setPasskeyBridge:)] && PasskeysHost();
}

bool oa_chrome_google_chrome_installed() {
  return [PasskeysHost() isChromeInstalled];
}

/// Takes the setting and whether Google Chrome is installed as they are now; documents loaded later follow it.
void oa_chrome_update_passkeys() {
  if (oa_chrome_offers_passkeys()) {
    [Engine() setPasskeyBridge:[PasskeysHost() isOn]];
  }
}

int oa_chrome_main(int argc,
                   const char** argv,
                   const oa_chrome_callbacks* callbacks,
                   void (*ready)(void* context),
                   void* ready_context) {
  g_callbacks = *callbacks;
  InstallRequestFilter();
  InstallSchemePages();
  Class<BrowserChromeEngine> chrome = Engine();
  if ([(Class)chrome respondsToSelector:@selector(setUserAgentProvider:)]) {
    [chrome setUserAgentProvider:^NSString*(NSString* url, NSString* frame) {
      return g_fairplay && (shared::NeedsSafariUserAgent(Text(url)) || shared::NeedsSafariUserAgent(Text(frame)))
                 ? @(shared::SafariUserAgent().c_str()) : nil;
    }];
  }
  oa_chrome_update_passkeys();
  // Google Chrome may have come or gone while the person was elsewhere.
  [NSNotificationCenter.defaultCenter addObserverForName:NSApplicationDidBecomeActiveNotification
                                                  object:nil
                                                   queue:NSOperationQueue.mainQueue
                                              usingBlock:^(NSNotification*) {
                                                oa_chrome_update_passkeys();
                                              }];
  return g_main(argc, argv, ^{
    ObserveProfileDownloads(@"OpenArcChromeProfileDownload", @"chrome-");
    Class<BrowserChromeEngine> engine = Engine();
    Class<OpenArcDownloadLocationBridge> location =
        (Class<OpenArcDownloadLocationBridge>)NSClassFromString(@"BrowserDownloadLocation");
    if ([(Class)engine respondsToSelector:@selector(setDownloadDirectoryResolver:)] &&
        [(Class)location respondsToSelector:@selector(followDownloadFolders:)]) {
      [location followDownloadFolders:^(NSString* (^resolve)(NSString*)) {
        [engine setDownloadDirectoryResolver:resolve];
      }];
    } else {
      FollowDownloadDirectory(engine);
    }
    ready(ready_context);
  });
}

/// Import directly into the profile even if its first page has no WebContents yet.
size_t oa_chrome_import_cookies(const char* profile_path, const char* cookies) {
  Class<BrowserChromeEngine> engine = Engine();
  if (!cookies || ![(Class)engine respondsToSelector:@selector(importCookies:profilePath:ephemeral:)]) {
    return 0;
  }
  NSString* path = profile_path ? [NSString stringWithUTF8String:profile_path] : nil;
  if (profile_path && !path.isAbsolutePath) {
    return 0;
  }
  NSData* data = [[NSString stringWithUTF8String:cookies] dataUsingEncoding:NSUTF8StringEncoding];
  NSArray* batch = data ? [NSJSONSerialization JSONObjectWithData:data options:0 error:nil] : nil;
  if (![batch isKindOfClass:NSArray.class] || !batch.count) {
    return 0;
  }
  NSInteger count = [engine importCookies:batch profilePath:path ephemeral:NO];
  return count > 0 ? static_cast<size_t>(count) : 0;
}

/// The profile's extensions as the framework lists them for the Mac app (`OpenArcCopyInstalledExtensionsJSON`): a JSON
/// array, or NULL. The caller frees it with oa_chrome_free_string.
char* oa_chrome_installed_extensions(const char* profile_path) {
  using Copy = char* (*)(const char*);
  auto copy = g_framework ? reinterpret_cast<Copy>(dlsym(g_framework, "OpenArcCopyInstalledExtensionsJSON")) : nullptr;
  return copy && profile_path ? copy(profile_path) : nullptr;
}

/// Runs an extension's toolbar action (`OpenArcRunExtensionAction`): what it did, as JSON (`kind` popup, sidePanel
/// or handled, with `urlString` for a popup), or NULL. The caller frees it with oa_chrome_free_string.
char* oa_chrome_run_extension_action(const char* profile_path, const char* extension_id) {
  using Run = char* (*)(const char*, const char*);
  auto run = g_framework ? reinterpret_cast<Run>(dlsym(g_framework, "OpenArcRunExtensionAction")) : nullptr;
  return run && profile_path && extension_id ? run(profile_path, extension_id) : nullptr;
}

/// Runs one of an extension's named commands (`OpenArcRunExtensionCommand`), as its shortcut does: whether it ran.
/// Engines from before the command bar ran them lack the call.
bool oa_chrome_run_extension_command(const char* profile_path, const char* extension_id, const char* command) {
  using Run = int (*)(const char*, const char*, const char*);
  auto run = g_framework ? reinterpret_cast<Run>(dlsym(g_framework, "OpenArcRunExtensionCommand")) : nullptr;
  return run && profile_path && extension_id && command && run(profile_path, extension_id, command) != 0;
}

/// Remove from OpenArc (`OpenArcRemoveExtension`): whether it went.
bool oa_chrome_remove_extension(const char* profile_path, const char* extension_id) {
  using Remove = int (*)(const char*, const char*);
  auto remove = g_framework ? reinterpret_cast<Remove>(dlsym(g_framework, "OpenArcRemoveExtension")) : nullptr;
  return remove && profile_path && extension_id && remove(profile_path, extension_id) != 0;
}

/// Turns an extension on or off (`OpenArcSetExtensionEnabled`): whether it did.
bool oa_chrome_set_extension_enabled(const char* profile_path, const char* extension_id, bool enabled) {
  using Set = int (*)(const char*, const char*, int);
  auto set = g_framework ? reinterpret_cast<Set>(dlsym(g_framework, "OpenArcSetExtensionEnabled")) : nullptr;
  return set && profile_path && extension_id && set(profile_path, extension_id, enabled ? 1 : 0) != 0;
}

void oa_chrome_free_string(char* value) {
  using Free = void (*)(char*);
  auto free_string = g_framework ? reinterpret_cast<Free>(dlsym(g_framework, "OpenArcFreeString")) : nullptr;
  if (free_string && value) {
    free_string(value);
  }
}

/// A page in `parent` loading `url`, with the data of the profile in `profile_path` (NULL: the window's own), or with
/// none kept (`ephemeral`, an incognito window's); Ladybird's with `ladybird`, else Chrome's.
static oa_page_id CreatePage(void* parent,
                             const char* url,
                             bool hidden,
                             const char* profile_path,
                             bool ephemeral,
                             bool ladybird = false) {
  NSString* address = [NSString stringWithUTF8String:url ?: ""];
  NSString* profile = profile_path ? [NSString stringWithUTF8String:profile_path] : nil;
  if (ladybird && !LadybirdEngine()) {
    return 0;
  }
  const oa_page_id page_id = NextPageID(ladybird ? kLadybirdPageTag : 0);
  OpenArcShellChromePageDelegate* delegate = NewDelegate(page_id);
  // As the Mac app's tabs do: the page starts blank, and the address loads as the page's own, so its title and
  // address are reported (the layer takes the address it starts on for the blank page every page has first).
  id<BrowserChromePage> page = ladybird ? [LadybirdEngine() pageWithURLString:@""
                                                                 profilePath:profile
                                                                   ephemeral:ephemeral
                                                                    delegate:delegate]
                                        : [Engine() pageWithURLString:@""
                                                          profilePath:profile
                                                            ephemeral:ephemeral
                                                             delegate:delegate];
  if (!page) {
    [g_delegates removeObjectForKey:@(page_id)];
    return 0;
  }
  g_pages[@(page_id)] = page;
  delegate.hidden = hidden;
  Embed(page, parent);
  [page setPageVisible:!hidden];
  if (address.length > 0) {
    [page loadWithUrlString:address];
  }
  if (g_callbacks.page_created) {
    g_callbacks.page_created(g_callbacks.context, page_id);
  }
  return page_id;
}

/// A page in `parent` loading `url`, with the data of the profile in `profile_path` (NULL: the window's own).
oa_page_id oa_chrome_page_create_in_profile(void* parent, const char* url, bool hidden, const char* profile_path) {
  return CreatePage(parent, url, hidden, profile_path, false);
}

/// A page that keeps no data, for an incognito window.
oa_page_id oa_chrome_page_create_ephemeral(void* parent, const char* url, bool hidden) {
  return CreatePage(parent, url, hidden, nullptr, true);
}

/// A Ladybird page in `parent` loading `url`; its id carries kLadybirdPageTag. 0 while Ladybird does not run.
oa_page_id oa_ladybird_page_create(void* parent, const char* url, bool hidden, const char* profile_path, bool ephemeral) {
  return CreatePage(parent, url, hidden, profile_path, ephemeral, true);
}

bool oa_chrome_page_attach(oa_page_id page, void* parent) {
  id<BrowserChromePage> chrome_page = Page(page);
  if (!chrome_page) {
    return false;
  }
  Embed(chrome_page, parent);
  OpenArcShellChromePageDelegate* delegate = g_delegates[@(page)];
  delegate.player.pageView = delegate.hidden ? nil : chrome_page.view;
  return true;
}

void oa_chrome_page_load(oa_page_id page, const char* url) {
  [Page(page) loadWithUrlString:[NSString stringWithUTF8String:url ?: ""]];
}

void oa_chrome_page_find(oa_page_id page, const char* text, bool forward, bool match_case, bool find_next) {
  [Page(page) findText:[NSString stringWithUTF8String:text ?: ""]
               forward:forward
             matchCase:match_case
              findNext:find_next];
}

void oa_chrome_page_stop_finding(oa_page_id page, bool clear_selection) {
  [Page(page) stopFindingClearingSelection:clear_selection];
}

void oa_chrome_page_command(oa_page_id page, int command) {
  id<BrowserChromePage> chrome_page = Page(page);
  switch (command) {
    case 0:
      [chrome_page goBack];
      break;
    case 1:
      [chrome_page goForward];
      break;
    case 2:
      [chrome_page reloadWithIgnoringCache:NO];
      break;
    case 3:
      [chrome_page stopLoading];
      break;
  }
}

/// Runs `script` in the page's main frame; `done` gets its value as text (NULL for none or an error), on the main
/// thread, once.
void oa_chrome_page_evaluate(oa_page_id page,
                             const char* script,
                             void (*done)(void* context, const char* value),
                             void* context) {
  id<BrowserChromePage> target = Page(page);
  if (!target) {
    done(context, NULL);
    return;
  }
  [target evaluate:[NSString stringWithUTF8String:script ?: ""]
        completion:^(NSString* value) {
          done(context, value.UTF8String);
        }];
}

/// A picture in sRGB, the colors GPUI draws in: the engine's copy keeps the display's color space, which GPUI
/// would read as sRGB.
static NSData* SRGBPNG(NSData* png) {
  NSBitmapImageRep* picture = png ? [NSBitmapImageRep imageRepWithData:png] : nil;
  NSBitmapImageRep* converted = [picture bitmapImageRepByConvertingToColorSpace:NSColorSpace.sRGBColorSpace
                                                               renderingIntent:NSColorRenderingIntentDefault];
  return [converted representationUsingType:NSBitmapImageFileTypePNG properties:@{}] ?: png;
}

/// Chromium's renderer process for the page, 0 without one: the task manager names a renderer by its tabs.
int32_t oa_chrome_page_renderer_process_id(oa_page_id page) {
  id<BrowserChromePage> target = Page(page);
  return [target respondsToSelector:@selector(rendererProcessID)] ? target.rendererProcessID : 0;
}

/// The whole page at most `pixel_width` pixels wide as PNG data, scaled while the engine copies it: the tab
/// switcher's picture. `done` gets the bytes (NULL and 0 without a page or a picture), on the main thread, once.
void oa_chrome_page_capture_preview(oa_page_id page,
                                    double pixel_width,
                                    void (*done)(void* context, const uint8_t* bytes, size_t length),
                                    void* context) {
  id<BrowserChromePage> target = Page(page);
  if (![target respondsToSelector:@selector(capturePreviewWithMaximumPixelWidth:completion:)]) {
    done(context, NULL, 0);
    return;
  }
  [target capturePreviewWithMaximumPixelWidth:pixel_width
                                   completion:^(NSData* engine_png) {
                                     NSData* png = SRGBPNG(engine_png);
                                     done(context, static_cast<const uint8_t*>(png.bytes), png.length);
                                   }];
}

/// An image of the page at its own size as PNG data, fetched with the page's profile (Capture Image in the page's
/// menu). `done` gets the bytes (NULL and 0 without a page or a picture), on the main thread, once.
void oa_chrome_page_download_image(oa_page_id page,
                                   const char* url,
                                   void (*done)(void* context, const uint8_t* bytes, size_t length),
                                   void* context) {
  id<BrowserChromePage> target = Page(page);
  if (![target respondsToSelector:@selector(downloadImageAtURLString:completion:)]) {
    done(context, NULL, 0);
    return;
  }
  [target downloadImageAtURLString:@(url ?: "")
                        completion:^(NSData* _Nullable png) {
                          done(context, static_cast<const uint8_t*>(png.bytes), png.length);
                        }];
}

/// A part of the page as shown, at full size, as the engine's PNG data: `x`, `y`, `width` and `height` are fractions of the
/// page's view, y downward (Capture Area). `done` gets the bytes (NULL and 0 without a page or a picture), on the main
/// thread, once.
void oa_chrome_page_capture_region(oa_page_id page,
                                   double x,
                                   double y,
                                   double width,
                                   double height,
                                   void (*done)(void* context, const uint8_t* bytes, size_t length),
                                   void* context) {
  id<BrowserChromePage> target = Page(page);
  if (!target) {
    done(context, NULL, 0);
    return;
  }
  [target capturePictureWithFraction:CGRectMake(x, y, width, height)
                          completion:^(NSData* png) {
                            done(context, static_cast<const uint8_t*>(png.bytes), png.length);
                          }];
}

void oa_chrome_page_set_muted(oa_page_id page, bool muted) {
  OpenArcShellChromePageDelegate* delegate = g_delegates[@(page)];
  delegate.muted = muted;
  delegate.player.muted = muted;
  [Page(page) setAudioMuted:muted];
}

/// Translates the page in place with Chrome's translate agent: 0 when it can't, 1 when it started, 2 when the page
/// is already in `language`.
int oa_chrome_page_translate(oa_page_id page, const char* language) {
  id<BrowserChromePage> target = Page(page);
  return target ? (int)[target translateToLanguage:[NSString stringWithUTF8String:language ?: "en"]] : 0;
}

void oa_chrome_page_revert_translation(oa_page_id page) {
  [Page(page) revertTranslation];
}

/// 0: not translated, 1: translating, 2: translated.
int oa_chrome_page_translation_state(oa_page_id page) {
  return (int)Page(page).translationState;
}

/// A media control from the shell's mini player: "play", "pause", "previoustrack" or "nexttrack", as the page's
/// Media Session takes them.
void oa_chrome_page_control_media(oa_page_id page, const char* action) {
  [Page(page) controlMedia:[NSString stringWithUTF8String:action ?: ""]];
}

/// The volume of the page's audio and video elements, from 0 to 1.
void oa_chrome_page_set_media_volume(oa_page_id page, double volume) {
  [Page(page) setMediaVolume:volume];
}

/// Where pages' getDisplayMedia() and their tab shares go; set once.
void oa_chrome_set_display_share(void (*requested)(void* context, oa_page_id page, uint64_t request,
                                                   const char* origin),
                                 void (*changed)(void* context, oa_page_id page, oa_page_id shared),
                                 void* context) {
  g_display_media_requested = requested;
  g_tab_share_changed = changed;
  g_display_share_context = context;
}

/// Answers a getDisplayMedia() request: `tab` shares that page as a tab; otherwise `media_id` names a screen or a
/// window ("screen:<display>:0"), and NULL or empty refuses.
void oa_chrome_display_media_answer(uint64_t request, const char* media_id, oa_page_id tab) {
  void (^completion)(NSString* _Nullable) = g_display_media_completions[@(request)];
  if (!completion) {
    return;
  }
  [g_display_media_completions removeObjectForKey:@(request)];
  [g_display_media_owners removeObjectForKey:@(request)];
  NSString* source = nil;
  if (tab) {
    id<BrowserChromePage> shared = Page(tab);
    source = [shared respondsToSelector:@selector(tabCaptureID)] ? shared.tabCaptureID : nil;
  } else if (media_id && *media_id) {
    source = [NSString stringWithUTF8String:media_id];
  }
  completion(source);
}

/// Shares `tab` in place of the tab `page` shares now.
bool oa_chrome_page_share_tab_instead(oa_page_id page, oa_page_id tab) {
  id<BrowserChromePage> capturer = Page(page);
  id<BrowserChromePage> shared = Page(tab);
  return shared && [capturer respondsToSelector:@selector(shareTabInstead:)] && [capturer shareTabInstead:shared];
}

/// Puts the page's playing video in Picture in Picture, or takes it out.
void oa_chrome_page_set_picture_in_picture(oa_page_id page, bool active) {
  id<BrowserChromePage> chrome_page = Page(page);
  if ([chrome_page respondsToSelector:@selector(setPictureInPicture:)]) {
    [chrome_page setPictureInPicture:active];
  }
}

/// The explicit menu command also accepts a paused video, as in the native browser window.
void oa_chrome_page_toggle_picture_in_picture(oa_page_id page) {
  [Page(page) togglePictureInPicture];
}

void oa_chrome_page_exit_fullscreen(oa_page_id page) {
  id<BrowserChromePage> chrome_page = Page(page);
  if (chrome_page.isFullscreen) {
    [chrome_page exitFullscreen];
  }
}

void oa_chrome_page_set_hidden(oa_page_id page, bool hidden) {
  OpenArcShellChromePageDelegate* delegate = g_delegates[@(page)];
  delegate.hidden = hidden;
  [Page(page) setPageVisible:!hidden];
  delegate.player.pageView = hidden ? nil : Page(page).view;
}

void oa_chrome_page_set_focus(oa_page_id page, bool focus) {
  if (focus) {
    [Page(page) focus];
  }
}

void oa_chrome_page_close(oa_page_id page) {
  id<BrowserChromePage> chrome_page = Page(page);
  if (!chrome_page) {
    return;
  }
  CancelDisplayRequests(page);
  [chrome_page close];
  [g_pages removeObjectForKey:@(page)];
  [g_delegates removeObjectForKey:@(page)];
  if (g_callbacks.page_closed) {
    g_callbacks.page_closed(g_callbacks.context, page);
  }
}

bool oa_chrome_page_close_asking(oa_page_id page) {
  id<BrowserChromePage> chrome_page = Page(page);
  return [(id)chrome_page respondsToSelector:@selector(closeRunningUnloadHandlers)] &&
         [chrome_page closeRunningUnloadHandlers];
}

/// Ladybird's pages close without telling the shell every page closed, and Ladybird pauses its downloads; the
/// process's engine ends the loop.
void oa_ladybird_quit(void) {
  if (!g_ladybird_running) {
    return;
  }
  for (NSNumber* page in g_pages.allKeys) {
    if (page.unsignedLongLongValue & kLadybirdPageTag) {
      oa_chrome_page_close(page.unsignedLongLongValue);
    }
  }
  [LadybirdEngine() quit];
}

void oa_chrome_quit(void) {
  Class<OpenArcBatterySaver> saver = g_battery_saver;
  g_battery_saver = Nil;
  [saver stop];
  for (NSNumber* page in g_pages.allKeys) {
    oa_chrome_page_close(page.unsignedLongLongValue);
  }
  if (g_callbacks.all_pages_closed) {
    g_callbacks.all_pages_closed(g_callbacks.context);
  }
  [Engine() quit];
}

/// Fills a saved sign-in into the frame the page announced, while its address still starts with `url_prefix`.
void oa_chrome_page_fill_password(oa_page_id page,
                                  const char* frame,
                                  const char* url_prefix,
                                  const char* username,
                                  const char* password) {
  id<BrowserChromePage> chrome_page = g_pages[@(page)];
  if (![chrome_page respondsToSelector:@selector(fillPasswordInFrame:urlPrefix:username:password:)]) {
    return;
  }
  [chrome_page fillPasswordInFrame:@(frame ?: "")
                         urlPrefix:@(url_prefix ?: "")
                          username:@(username ?: "")
                          password:@(password ?: "")];
}

/// Cancels a download a layer reported.
void oa_chrome_download_cancel(uint32_t download) {
  if (download & kLadybirdDownloadTag) {
    [LadybirdEngine() cancelDownloadWithID:[NSString stringWithFormat:@"ladybird-%u", download & ~kLadybirdDownloadTag]];
    return;
  }
  [Engine() cancelDownloadWithID:[NSString stringWithFormat:@"chrome-%u", download]];
}

/// Lets a download reported as insecure or harmful finish.
void oa_chrome_download_accept_insecure(uint32_t download) {
  if ([(Class)Engine() respondsToSelector:@selector(acceptInsecureDownloadWithID:)]) {
    [Engine() acceptInsecureDownloadWithID:[NSString stringWithFormat:@"chrome-%u", download]];
  }
}

bool oa_chrome_popup_pending(uint64_t request) {
  return g_popup_replies[@(request)] != nil;
}

void oa_chrome_popup_reply(uint64_t request, bool shown) {
  FinishPopup(request, shown);
}

/// Answers a permission prompt the shell showed: 1 allows, 0 blocks, -1 closes it without an answer.
void oa_chrome_permission_answer(uint64_t prompt, int answer) {
  void (^decision)(NSNumber* _Nullable) = g_permission_decisions[@(prompt)];
  if (!decision) {
    return;
  }
  [g_permission_decisions removeObjectForKey:@(prompt)];
  decision(answer < 0 ? nil : @(answer == 1));
}

// MARK: - Input for Ladybird's pages

// DevTools' input methods for a Ladybird page, which answers only scripts and screenshots, as the Mac app's
// BrowserPeerPageInput gives them: the agent CLI's clicks, keys and text arrive as AppKit events in the page's view, so
// the page takes them as the person's own, user activation included. Points are CSS pixels of the viewport.

typedef void (^PeerDevTools)(NSString* method, NSString* params, void (^done)(NSString* _Nullable));

static bool PeerInputHandles(NSString* method) {
  return [@[ @"Input.dispatchMouseEvent", @"Input.dispatchKeyEvent", @"Input.insertText", @"Page.reload" ]
      containsObject:method];
}

/// The engine's own view, which takes text input.
static NSView* PeerTextClient(NSView* view) {
  if ([view conformsToProtocol:@protocol(NSTextInputClient)]) {
    return view;
  }
  for (NSView* subview in view.subviews) {
    if (NSView* found = PeerTextClient(subview)) {
      return found;
    }
  }
  return nil;
}

static NSView* PeerKeyTarget(NSView* view, NSWindow* window) {
  NSResponder* responder = window.firstResponder;
  if ([responder isKindOfClass:NSView.class] && [(NSView*)responder isDescendantOf:view]) {
    return (NSView*)responder;
  }
  return PeerTextClient(view);
}

static void PeerFocus(NSView* target, NSView* view, NSWindow* window) {
  NSResponder* responder = window.firstResponder;
  if ([responder isKindOfClass:NSView.class] && [(NSView*)responder isDescendantOf:view]) {
    return;
  }
  [window makeFirstResponder:target];
}

static NSEventModifierFlags PeerModifiers(NSDictionary* params) {
  const long bits = [params[@"modifiers"] longValue];
  NSEventModifierFlags flags = 0;
  if (bits & 1) flags |= NSEventModifierFlagOption;
  if (bits & 2) flags |= NSEventModifierFlagControl;
  if (bits & 4) flags |= NSEventModifierFlagCommand;
  if (bits & 8) flags |= NSEventModifierFlagShift;
  return flags;
}

static void PeerInsertText(NSView* view, NSWindow* window, NSString* text) {
  NSView* target = PeerKeyTarget(view, window);
  if ([target conformsToProtocol:@protocol(NSTextInputClient)]) {
    [(id<NSTextInputClient>)target insertText:text ?: @"" replacementRange:NSMakeRange(NSNotFound, 0)];
  }
}

static void PeerDispatchKey(NSDictionary* params, NSView* view, NSView* target, NSWindow* window) {
  static NSDictionary<NSString*, NSNumber*>* key_codes = @{
    @"Enter" : @36, @"Tab" : @48, @"Escape" : @53, @"Backspace" : @51, @"Delete" : @117, @"Space" : @49,
    @"ArrowUp" : @126, @"ArrowDown" : @125, @"ArrowLeft" : @123, @"ArrowRight" : @124, @"Home" : @115, @"End" : @119,
    @"PageUp" : @116, @"PageDown" : @121, @"KeyA" : @0, @"KeyS" : @1, @"KeyD" : @2, @"KeyF" : @3, @"KeyH" : @4,
    @"KeyG" : @5, @"KeyZ" : @6, @"KeyX" : @7, @"KeyC" : @8, @"KeyV" : @9, @"KeyB" : @11, @"KeyQ" : @12, @"KeyW" : @13,
    @"KeyE" : @14, @"KeyR" : @15, @"KeyY" : @16, @"KeyT" : @17, @"Digit1" : @18, @"Digit2" : @19, @"Digit3" : @20,
    @"Digit4" : @21, @"Digit6" : @22, @"Digit5" : @23, @"Digit9" : @25, @"Digit7" : @26, @"Digit8" : @28,
    @"Digit0" : @29, @"KeyO" : @31, @"KeyU" : @32, @"KeyI" : @34, @"KeyP" : @35, @"KeyL" : @37, @"KeyJ" : @38,
    @"KeyK" : @40, @"KeyN" : @45, @"KeyM" : @46,
  };
  // AppKit's characters for keys that type none.
  static NSDictionary<NSString*, NSNumber*>* function_keys = @{
    @"Tab" : @0x09, @"Escape" : @0x1B, @"Backspace" : @0x7F, @"Delete" : @(NSDeleteFunctionKey),
    @"ArrowUp" : @(NSUpArrowFunctionKey), @"ArrowDown" : @(NSDownArrowFunctionKey),
    @"ArrowLeft" : @(NSLeftArrowFunctionKey), @"ArrowRight" : @(NSRightArrowFunctionKey), @"Home" : @(NSHomeFunctionKey),
    @"End" : @(NSEndFunctionKey), @"PageUp" : @(NSPageUpFunctionKey), @"PageDown" : @(NSPageDownFunctionKey),
  };
  NSString* type = params[@"type"] ?: @"";
  NSString* code = params[@"code"] ?: @"";
  if ([type isEqualToString:@"char"]) {
    PeerInsertText(view, window, params[@"text"]);
    return;
  }
  NSString* characters = [params[@"text"] length] > 0 ? params[@"text"] : nil;
  if (!characters && function_keys[code]) {
    const unichar character = (unichar)function_keys[code].unsignedShortValue;
    characters = [NSString stringWithCharacters:&character length:1];
  }
  if (!characters && [params[@"key"] length] == 1) {
    characters = params[@"key"];
  }
  NSEvent* event = [NSEvent keyEventWithType:[type isEqualToString:@"keyUp"] ? NSEventTypeKeyUp : NSEventTypeKeyDown
                                    location:NSZeroPoint
                               modifierFlags:PeerModifiers(params)
                                   timestamp:NSProcessInfo.processInfo.systemUptime
                                windowNumber:window.windowNumber
                                     context:nil
                                  characters:characters ?: @""
                 charactersIgnoringModifiers:characters ?: @""
                                   isARepeat:NO
                                     keyCode:key_codes[code].unsignedShortValue];
  if (!event) {
    return;
  }
  PeerFocus(target, view, window);
  NSView* responder = PeerKeyTarget(view, window) ?: target;
  if ([type isEqualToString:@"keyUp"]) {
    [responder keyUp:event];
  } else {
    [responder keyDown:event];
  }
}

static void PeerDispatchMouse(NSDictionary* params, NSSize viewport, NSView* view, NSWindow* window,
                              PeerDevTools devtools) {
  const double x = [params[@"x"] doubleValue];
  const double y = [params[@"y"] doubleValue];
  NSString* type = params[@"type"] ?: @"";
  if ([type isEqualToString:@"mouseWheel"]) {
    // AppKit makes no wheel event for a window; the scroller under the point scrolls as a wheel would. The body of a
    // page whose root element clips nothing gives its overflow to the viewport and scrolls nothing itself.
    NSString* script = [NSString
        stringWithFormat:@"(() => { let e = document.elementFromPoint(%g, %g);\n"
                         @"const viewport = (n) => n === document.body && "
                         @"getComputedStyle(document.documentElement).overflowY === 'visible';\n"
                         @"while (e && (viewport(e) || !(e.scrollHeight > e.clientHeight && "
                         @"/(auto|scroll)/.test(getComputedStyle(e).overflowY)))) {\ne = e.parentElement; }\n"
                         @"(e || document.scrollingElement || document.documentElement).scrollBy(%g, %g); })()",
                         x, y, [params[@"deltaX"] doubleValue], [params[@"deltaY"] doubleValue]];
    NSData* body = [NSJSONSerialization dataWithJSONObject:@{@"expression" : script} options:0 error:nil];
    devtools(@"Runtime.evaluate", body ? [[NSString alloc] initWithData:body encoding:NSUTF8StringEncoding] : @"{}",
             ^(NSString*) {
             });
    return;
  }
  const NSRect bounds = view.bounds;
  const double local_y = y * bounds.size.height / viewport.height;
  const NSPoint local = NSMakePoint(x * bounds.size.width / viewport.width,
                                    view.isFlipped ? local_y : bounds.size.height - local_y);
  const NSPoint location = [view convertPoint:local toView:nil];
  NSString* button = params[@"button"] ?: @"left";
  const bool pressed = [type isEqualToString:@"mousePressed"];
  const bool released = [type isEqualToString:@"mouseReleased"];
  NSEventType kind;
  if ([type isEqualToString:@"mouseMoved"]) {
    kind = NSEventTypeMouseMoved;
  } else if (pressed || released) {
    if ([button isEqualToString:@"right"]) {
      kind = pressed ? NSEventTypeRightMouseDown : NSEventTypeRightMouseUp;
    } else if ([button isEqualToString:@"middle"]) {
      kind = pressed ? NSEventTypeOtherMouseDown : NSEventTypeOtherMouseUp;
    } else {
      kind = pressed ? NSEventTypeLeftMouseDown : NSEventTypeLeftMouseUp;
    }
  } else {
    return;
  }
  NSNumber* clicks = params[@"clickCount"];
  NSEvent* event = [NSEvent mouseEventWithType:kind
                                      location:location
                                 modifierFlags:PeerModifiers(params)
                                     timestamp:NSProcessInfo.processInfo.systemUptime
                                  windowNumber:window.windowNumber
                                       context:nil
                                   eventNumber:0
                                    clickCount:clicks ? clicks.integerValue : (kind == NSEventTypeMouseMoved ? 0 : 1)
                                      pressure:pressed ? 1 : 0];
  if (!event) {
    return;
  }
  switch (kind) {
    case NSEventTypeMouseMoved: [view mouseMoved:event]; break;
    case NSEventTypeLeftMouseDown: [view mouseDown:event]; break;
    case NSEventTypeLeftMouseUp: [view mouseUp:event]; break;
    case NSEventTypeRightMouseDown: [view rightMouseDown:event]; break;
    case NSEventTypeRightMouseUp: [view rightMouseUp:event]; break;
    case NSEventTypeOtherMouseDown: [view otherMouseDown:event]; break;
    default: [view otherMouseUp:event]; break;
  }
}

/// Answers an input method for `page`'s view: "{}", or nil when the page has no window to take events.
static void PeerInput(id<BrowserChromePage> page, NSString* method, NSString* params_json, PeerDevTools devtools,
                      void (^completion)(NSString* _Nullable)) {
  NSDictionary* params = [NSJSONSerialization JSONObjectWithData:[params_json dataUsingEncoding:NSUTF8StringEncoding]
                                                         options:0
                                                           error:nil];
  if (![params isKindOfClass:NSDictionary.class]) {
    params = @{};
  }
  NSView* view = page.view;
  NSWindow* window = view.window;
  NSView* target = PeerTextClient(view);
  if (!window || !target) {
    completion(nil);
    return;
  }
  if ([method isEqualToString:@"Page.reload"]) {
    [page reloadWithIgnoringCache:[params[@"ignoreCache"] boolValue]];
    completion(@"{}");
  } else if ([method isEqualToString:@"Input.insertText"]) {
    PeerFocus(target, view, window);
    PeerInsertText(view, window, params[@"text"]);
    completion(@"{}");
  } else if ([method isEqualToString:@"Input.dispatchKeyEvent"]) {
    PeerDispatchKey(params, view, target, window);
    completion(@"{}");
  } else {
    NSString* size = @"{\"expression\":\"[innerWidth, innerHeight]\",\"returnByValue\":true}";
    devtools(@"Runtime.evaluate", size, ^(NSString* answer) {
      NSDictionary* object = answer ? [NSJSONSerialization JSONObjectWithData:[answer dataUsingEncoding:NSUTF8StringEncoding]
                                                                       options:0
                                                                         error:nil]
                                    : nil;
      NSArray* value = [object isKindOfClass:NSDictionary.class] ? object[@"result"][@"value"] : nil;
      if (![value isKindOfClass:NSArray.class] || value.count != 2 || [value[0] doubleValue] <= 0 ||
          [value[1] doubleValue] <= 0) {
        completion(nil);
        return;
      }
      PeerDispatchMouse(params, NSMakeSize([value[0] doubleValue], [value[1] doubleValue]), target, window, devtools);
      completion(@"{}");
    });
  }
}

/// Runs a DevTools protocol method on the page (`params` JSON); `done` gets the result's JSON, NULL on failure, on the
/// main thread, once. A Ladybird page answers scripts and screenshots; its input arrives as AppKit events instead.
void oa_chrome_page_devtools(oa_page_id page,
                             const char* method,
                             const char* params,
                             void (*done)(void* context, const char* result),
                             void* context) {
  id<BrowserChromePage> target = Page(page);
  if (!target) {
    done(context, NULL);
    return;
  }
  NSString* name = @(method ?: "");
  NSString* params_json = @(params ?: "{}");
  const bool ladybird = page & kLadybirdPageTag;
  if (ladybird && [name isEqualToString:@"Page.getNavigationHistory"]) {
    // Ladybird exposes its history on the page itself, outside its DevTools bridge.
    NSArray* entries = target.navigationEntries;
    if (!entries) {
      done(context, NULL);
      return;
    }
    NSDictionary* history = @{@"currentIndex" : @(target.currentNavigationIndex), @"entries" : entries};
    NSData* data = [NSJSONSerialization dataWithJSONObject:history options:0 error:nil];
    NSString* result = data ? [[NSString alloc] initWithData:data encoding:NSUTF8StringEncoding] : nil;
    done(context, result.UTF8String);
    return;
  }
  PeerDevTools devtools = ^(NSString* devtools_method, NSString* devtools_params, void (^answered)(NSString*)) {
    [target executeDevToolsMethod:devtools_method params:devtools_params completion:answered];
  };
  devtools(name, params_json, ^(NSString* result) {
    if (result != nil || !ladybird || !PeerInputHandles(name)) {
      done(context, result.UTF8String);
      return;
    }
    PeerInput(target, name, params_json, devtools, ^(NSString* answer) {
      done(context, answer.UTF8String);
    });
  });
}

/// The page profile's content setting `kind` for a site (`url` empty: the profile's default), numbered as
/// Chromium's ContentSetting; -1 when the engine can't say.
int oa_chrome_page_content_setting(oa_page_id page, const char* url, const char* kind) {
  id<BrowserChromePage> target = Page(page);
  if (![target respondsToSelector:@selector(contentSettingForURLString:kind:)]) {
    return -1;
  }
  return (int)[target contentSettingForURLString:@(url ?: "") kind:@(kind ?: "")];
}

/// Sets the page profile's content setting `kind` for a site; 0 is the profile's default.
void oa_chrome_page_set_content_setting(oa_page_id page, const char* url, const char* kind, int value) {
  id<BrowserChromePage> target = Page(page);
  if ([target respondsToSelector:@selector(setContentSetting:forURLString:kind:)]) {
    [target setContentSetting:value forURLString:@(url ?: "") kind:@(kind ?: "")];
  }
}

/// Reloads the page past its cache.
void oa_chrome_page_reload_ignoring_cache(oa_page_id page) {
  [Page(page) reloadWithIgnoringCache:YES];
}

/// The page's zoom level: 0 is 100 %, each step of 1 a factor of 1.2; Chrome keeps it per site.
double oa_chrome_page_zoom_level(oa_page_id page) {
  return Page(page).zoomLevel;
}

void oa_chrome_page_set_zoom_level(oa_page_id page, double level) {
  Page(page).zoomLevel = level;
}

/// Prints the page through Chrome's print preview.
void oa_chrome_page_print(oa_page_id page) {
  [Page(page) print];
}

/// Chrome's Cast dialog over the page; an engine without it does nothing.
void oa_chrome_page_cast(oa_page_id page) {
  id<BrowserChromePage> target = Page(page);
  if ([target respondsToSelector:@selector(cast)]) {
    [target cast];
  }
}

/// The page's Developer Tools on `panel` ("console", "network", "inspect"), or opened and closed in turn with NULL.
void oa_chrome_page_show_devtools(oa_page_id page, const char* panel) {
  id<BrowserChromePage> target = Page(page);
  if ([target respondsToSelector:@selector(showDevToolsPanel:)]) {
    [target showDevToolsPanel:panel ? @(panel) : nil];
  }
}

/// Sends an editing or text action (`copyToFindPboard:`, `centerSelectionInVisibleArea:`) to Chrome's view of the
/// page; whether a view took it.
bool oa_chrome_page_send_action(oa_page_id page, const char* selector) {
  id<BrowserChromePage> target = Page(page);
  if (selector == nullptr || ![target respondsToSelector:@selector(sendAction:)]) {
    return false;
  }
  return [target sendAction:NSSelectorFromString(@(selector))];
}

/// Saves the page through Chrome's own Save Page: `format` 0 is the complete page, 1 a single file, 2 HTML only.
bool oa_chrome_page_save(oa_page_id page, const char* path, int format) {
  id<BrowserChromePage> target = Page(page);
  if (path == nullptr || ![target respondsToSelector:@selector(savePageToPath:format:)]) {
    return false;
  }
  return [target savePageToPath:@(path) format:format];
}

/// The page's certificate chain, leaf first, each certificate's DER bytes handed to `add` with `list`.
void oa_chrome_page_certificate_chain(oa_page_id page,
                                      void (*add)(void* list, const uint8_t* bytes, size_t length),
                                      void* list) {
  for (NSData* certificate in Page(page).certificateChain) {
    add(list, static_cast<const uint8_t*>(certificate.bytes), certificate.length);
  }
}

}  // extern "C"
