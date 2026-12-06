#ifndef OPENARC_BROWSER_CHROME_ENGINE_H_
#define OPENARC_BROWSER_CHROME_ENGINE_H_

// The contract between OpenArc and its Chrome engine: Chrome's own framework with OpenArc's layer
// linked in (Chromium/engine). The app never links the framework. It loads it at launch when the
// Chrome engine is chosen and reaches the layer by name (NSClassFromString, dlsym), so one bundle
// carries CEF and the Chrome engine side by side. Chromium/engine/apply.sh copies this header into the
// Chromium tree, so both sides compile against the same declarations.

#import <AppKit/AppKit.h>

NS_ASSUME_NONNULL_BEGIN

@protocol BrowserPeerPage;

/// What a page that is not a CEF browser tells its tab: a WebKit page or a Chrome engine page. The
/// selectors match BrowserWebKitPageDelegate, so the tab controller answers both kinds the same way.
@protocol BrowserPeerPageDelegate <NSObject>
- (void)webKitPageDidChangeTitle:(id)page;
- (void)webKitPageDidChangeURL:(id)page;
- (void)webKitPageDidChangeLoading:(id)page;
- (void)webKitPageDidChangeNavigationState:(id)page;
- (void)webKitPage:(id)page didChangeFaviconURLString:(nullable NSString *)urlString;
- (void)webKitPage:(id)page openURLStringInNewTab:(NSString *)urlString inBackground:(BOOL)inBackground;
- (void)webKitPageDidRequestClose:(id)page;
- (void)webKitPage:(id)page
    didChangeMediaAudible:(BOOL)audible
                  playing:(BOOL)playing
                   paused:(BOOL)paused
                    video:(BOOL)video
                    title:(NSString *)title;
- (void)webKitPage:(id)page didChangeFullscreen:(BOOL)fullscreen;
- (void)webKitPage:(id)page didChangeCaptureVideo:(BOOL)video audio:(BOOL)audio;
- (void)webKitPage:(id)page didFindMatch:(BOOL)found;
- (void)webKitPageDidBecomeFocused:(id)page;
@end

/// A page the tab controller shows without CEF. BrowserWebKitPage has these members as it is; a Chrome
/// engine page (OpenArcChromePage in the framework) has them too.
@protocol BrowserPeerPage <NSObject>
@property(nonatomic, readonly) NSView *view;
@property(nonatomic, readonly) NSString *title;
@property(nonatomic, readonly) NSString *urlString;
@property(nonatomic, readonly) BOOL isLoading;
@property(nonatomic, readonly) BOOL canGoBack;
@property(nonatomic, readonly) BOOL canGoForward;
@property(nonatomic, readonly) BOOL isFullscreen;
@property(nonatomic) double zoomLevel;
@property(nonatomic, readonly) NSArray<NSDictionary<NSString *, NSString *> *> *navigationEntries;
@property(nonatomic, readonly) NSInteger currentNavigationIndex;
@property(nonatomic, readonly) NSArray<NSData *> *certificateChain;
- (void)loadWithUrlString:(NSString *)urlString;
- (void)goBack;
- (void)goForward;
- (void)goToHistoryOffset:(NSInteger)offset;
- (void)reloadWithIgnoringCache:(BOOL)ignoringCache;
- (void)stopLoading;
- (void)focus;
- (void)evaluate:(NSString *)script completion:(void (^)(NSString *_Nullable))completion;
- (void)find:(NSString *)text forward:(BOOL)forward matchCase:(BOOL)matchCase;
- (void)stopFinding;
- (void)setAudioMuted:(BOOL)muted;
- (void)setMediaVolume:(double)volume;
- (void)controlMedia:(NSString *)action;
- (void)togglePictureInPicture;
- (void)exitFullscreen;
- (void)selectedTextWithCompletion:(void (^)(NSString *_Nullable))completion;
- (void)capturePictureWithCompletion:(void (^)(NSData *_Nullable))completion;
- (void)capturePictureWithFraction:(CGRect)fraction completion:(void (^)(NSData *_Nullable))completion;
- (void)print;
- (void)close;
@optional
/// The whole page at most `pixelWidth` pixels wide, scaled while it is captured: the tab switcher's
/// picture. Without it the controller captures the page at full size.
- (void)capturePreviewWithMaximumPixelWidth:(CGFloat)pixelWidth completion:(void (^)(NSData *_Nullable))completion;
@end

/// The tab controller's side of a Chrome engine page, beyond what a WebKit page reports.
@protocol BrowserChromePageDelegate <BrowserPeerPageDelegate>
/// A link or script in `page` opened `opened`, which already has its contents (and `window.opener`).
- (void)chromePage:(id)page didOpenPage:(id<BrowserPeerPage>)opened inBackground:(BOOL)inBackground;
/// A find in the page reported its matches.
- (void)chromePage:(id)page
    didFindMatches:(NSInteger)matchCount
     activeOrdinal:(NSInteger)activeMatchOrdinal
       finalUpdate:(BOOL)finalUpdate;
/// The address of the link under the pointer, empty when there is none.
- (void)chromePage:(id)page didChangeStatus:(NSString *)status;
/// The page's renderer crashed or was killed; errorCode is Chromium's termination status.
- (void)chromePage:(id)page renderProcessTerminatedWithErrorCode:(NSInteger)errorCode;
/// A key press in the page. Before the page sees it (`unhandled` NO), YES keeps it from the page; after
/// the page left it alone (`unhandled` YES), YES means the app used it. The layer offers what is left to
/// the main menu.
- (BOOL)chromePage:(id)page handleKeyEvent:(NSEvent *)event unhandled:(BOOL)unhandled;
/// A download this page started, or one of its profile with no page of its own. `info` holds id,
/// fileName, url, fullPath, receivedBytes, totalBytes, currentSpeed (bytes a second) and state, a
/// BrowserDownloadState raw value ("inProgress", "completed", "canceled" or "interrupted").
- (void)chromePage:(id)page didUpdateDownload:(NSDictionary<NSString *, id> *)info;
/// One of Chrome's permission prompts for the page (location, notifications, camera, microphone and the rest),
/// shown by the app instead of Chrome's bubble. `kinds` are BrowserSitePermissionKind raw values ("other" for a
/// request without a name of its own). `decision` runs once on the main thread: YES allows, NO blocks, nil closes
/// the prompt without an answer. NO leaves the prompt to Chrome.
- (BOOL)chromePage:(id)page
    requestSitePermissionPrompt:(uint64_t)promptID
                         origin:(NSString *)origin
                          kinds:(NSArray<NSString *> *)kinds
                       decision:(void (^)(NSNumber *_Nullable allowed))decision;
/// Chrome took the prompt back (a navigation, the page closing, a request ahead of it); its `decision` does
/// nothing now.
- (void)chromePage:(id)page didWithdrawSitePermissionPrompt:(uint64_t)promptID;
@optional
/// A video of the page entered or left Picture in Picture.
- (void)chromePage:(id)page didChangePictureInPicture:(BOOL)active;
/// A frame of the page has a password form, once per document. `frameID` names the frame for
/// `fillPasswordInFrame:urlPrefix:username:password:`; `urlString` is the frame's own address.
- (void)chromePage:(id)page didFindPasswordFormInFrame:(NSString *)frameID urlString:(NSString *)urlString;
/// A sign-in Chrome's password manager saw sent and would ask to save. The app asks instead and keeps it in its
/// own store; Chrome shows nothing and saves nothing. `urlString` is the address of the frame whose form sent it.
- (void)chromePage:(id)page
    didSubmitPasswordWithURLString:(NSString *)urlString
                          username:(NSString *)username
                          password:(NSString *)password;
/// The page asks to be shown: window.focus() from another page, a click on one of its notifications.
- (void)chromePageRequestsActivation:(id)page;
/// The page's getDisplayMedia(): the app shows its screen share picker. `completion` runs once on the main thread
/// with the DesktopMediaID string of the picked screen or window, or nil when the person cancelled.
- (void)chromePage:(id)page
    requestScreenShareForOrigin:(NSString *)origin
                     completion:(void (^)(NSString *_Nullable mediaID))completion;
/// The page's beforeunload kept it as its tab was closing (`closeRunningUnloadHandlers`): the tab stays.
- (void)chromePageDidCancelClose:(id)page;
/// A page that sizes itself to its content (`setAutoResizeMinSize:maxSize:`) took a new size.
- (void)chromePage:(id)page didAutoResizeToSize:(NSSize)size;
/// A link the page opens somewhere other than itself, before Chrome opens it as a tab: YES when the app opened it
/// (Peek for a shift-click, a small window for an Option-Command-click). `disposition` numbers as
/// `cef_window_open_disposition_t` (Chromium's WindowOpenDisposition) does.
- (BOOL)chromePage:(id)page
     openURLString:(NSString *)urlString
       disposition:(NSInteger)disposition
       userGesture:(BOOL)userGesture;
/// An address a frame of the page is about to load or be redirected to: YES when the app takes it instead (a web
/// sign-in's callback, an app's link, a shared page's Add to OpenArc button) and Chrome cancels the navigation.
- (BOOL)chromePage:(id)page handsOverURLString:(NSString *)urlString mainFrame:(BOOL)mainFrame;
/// A link clicked in the page (not typed, restored, scripted or a form post): YES when the app shows it in Peek
/// instead, as its setting for links from pinned tabs says, and Chrome cancels the navigation.
- (BOOL)chromePage:(id)page peeksLinkToURLString:(NSString *)urlString;
/// The page is about to load or be redirected to an address (not Back or Forward, not a form post): YES when the
/// app moves the tab to WebKit for it, a site that plays its protected video there, and Chrome cancels the load.
- (BOOL)chromePage:(id)page movesToWebKitURLString:(NSString *)urlString;
/// What one of the app's scripts in a frame's main world posted over the page bridge, as CEF's renderer sends it
/// in a process message: `channel` names the script ("forms", "protectedMedia", "fairPlay", "protectedVideo"),
/// `json` the message, `data` a media fragment's bytes. `frameID` names the frame for
/// `deliverBridgeMessage:channel:frameID:urlPrefix:`; `frameURLString` is its own address.
- (void)chromePage:(id)page
    didReceiveBridgeMessage:(NSString *)json
                    channel:(NSString *)channel
                       data:(nullable NSData *)data
                    frameID:(NSString *)frameID
             frameURLString:(NSString *)frameURLString
                  mainFrame:(BOOL)mainFrame;
/// The scripts a frame's new document runs as it starts, in order, in the page's own world: the shared theme, the
/// filter lists' hiding styles, the site's Boost. `documentURLString` is the page's address.
- (NSArray<NSString *> *)chromePage:(id)page
    scriptsForDocumentInFrameWithURLString:(NSString *)frameURLString
                         documentURLString:(NSString *)documentURLString
                                 mainFrame:(BOOL)mainFrame;
@end

/// A Chrome engine page, as the layer makes it.
@protocol BrowserChromePage <BrowserPeerPage>
@property(nonatomic, weak, nullable) id<BrowserChromePageDelegate> delegate;
/// Chromium's renderer process for the page, 0 without one.
@property(nonatomic, readonly) int rendererProcessID;
/// Runs a DevTools protocol method on the page; the result is JSON, or nil on failure.
- (void)executeDevToolsMethod:(NSString *)method
                       params:(NSString *)paramsJSON
                   completion:(void (^)(NSString *_Nullable result))completion;
- (void)findText:(NSString *)text forward:(BOOL)forward matchCase:(BOOL)matchCase findNext:(BOOL)findNext;
- (void)stopFindingClearingSelection:(BOOL)clearSelection;
/// Shows the page's Developer Tools: nil for the last panel, or "console", "network" or "inspect".
- (void)showDevToolsPanel:(nullable NSString *)panel;
/// The page is on screen (or kept drawn) or not, which Chromium's scheduling follows.
- (void)setPageVisible:(BOOL)visible;
/// Sends a Cocoa action such as `copy:` to the page's view. NO without such a view.
- (BOOL)sendAction:(SEL)action;
@optional
/// Puts the page's playing video in Picture in Picture, or takes it out, as a tab switch does.
- (void)setPictureInPicture:(BOOL)active;
/// Fills a saved sign-in into the frame `frameID` named (an empty one is the main frame), only while the frame's
/// address still starts with `urlPrefix`, the saved sign-in's origin.
- (void)fillPasswordInFrame:(NSString *)frameID
                  urlPrefix:(NSString *)urlPrefix
                   username:(NSString *)username
                   password:(NSString *)password;
/// Translates the page in place with Chrome's translate agent: 0 when it can't be (an internal address), 1 when
/// translation started, 2 when the page is already in `language`. As CEF's OpenArcTranslatePage answers.
- (NSInteger)translateToLanguage:(NSString *)language;
- (void)revertTranslation;
/// 0: not translated, 1: translating, 2: translated.
@property(nonatomic, readonly) NSInteger translationState;
/// The page sizes itself to its content between these sizes (an extension's popup), as CEF's auto resize does.
- (void)setAutoResizeMinSize:(NSSize)minSize maxSize:(NSSize)maxSize;
/// The page has beforeunload, pagehide or unload handlers to run before it closes.
@property(nonatomic, readonly) BOOL runsUnloadHandlersOnClose;
/// Closes the page as a tab closes in Chrome: its beforeunload may ask, then its pagehide and unload run. NO when
/// the page has no such handlers, and nothing happened: close it with `close`. YES when the page goes later; it
/// then reports `webKitPageDidRequestClose:`, or `chromePageDidCancelClose:` when its beforeunload kept it.
- (BOOL)closeRunningUnloadHandlers;
/// A content setting of the page's profile for a site (`urlString` empty: the profile's default), as CEF's
/// request context reads and sets them. `kind` is the site settings' name for it (location, notifications,
/// clipboard, popups, sound, automaticDownloads, midi, windowManagement, localFonts, idleDetection,
/// autoPictureInPicture); values number as `cef_content_setting_values_t` (Chromium's ContentSetting) does, -1 for
/// a kind the engine doesn't know.
- (NSInteger)contentSettingForURLString:(NSString *)urlString kind:(NSString *)kind;
/// Hands `json` to the app's script of `channel` in a frame (`frameID` nil: the page's own), as CEF's browser sends
/// it in a process message. With `urlPrefix`, only while the frame's address starts there.
- (void)deliverBridgeMessage:(NSString *)json
                     channel:(NSString *)channel
                     frameID:(nullable NSString *)frameID
                   urlPrefix:(nullable NSString *)urlPrefix;
/// Save Page As through Chrome's Save Page: `format` 0 saves the page with its files in a folder beside it, 1 a
/// single MHTML file, 2 the HTML alone. NO when Chrome did not start saving.
- (BOOL)savePageToPath:(NSString *)path format:(NSInteger)format;
- (void)setContentSetting:(NSInteger)value forURLString:(NSString *)urlString kind:(NSString *)kind;
@end

/// The engine's entry points, as class methods of OpenArcChromeEngine in the framework.
@protocol BrowserChromeEngine <NSObject>
/// A new page for a tab: `profilePath` is the profile's folder, nil for the default one; ephemeral pages keep no data.
+ (id<BrowserChromePage>)pageWithURLString:(NSString *)urlString
                               profilePath:(nullable NSString *)profilePath
                                 ephemeral:(BOOL)ephemeral
                                  delegate:(id<BrowserChromePageDelegate>)delegate;
/// The Chromium version the framework was built from, as "148.0.7778.180".
+ (NSString *)chromiumVersion;
/// The pages of OpenArc's own `openarc://` addresses (an Easel's or a note's tab), which Chrome has no scheme
/// for: `provider` returns a page's HTML and sets `statusCode` (200 before the call), or returns nil when the app
/// took the address itself (a shared page's Add to OpenArc button) and the navigation stops. Set before the
/// engine starts; runs on the main thread.
+ (void)setSchemePageProvider:(NSString *_Nullable (^)(NSString *urlString, NSInteger *statusCode))provider;
/// Stops a running download a page reported.
+ (void)cancelDownloadWithID:(NSString *)downloadID;
/// Asks Chrome to close its windows and quit; `OpenArcChromeEngineMain` returns once it has.
+ (void)quit;
@optional
/// The user agent a page's request goes out with instead of Chrome's, without Chrome's client hints, or nil: Safari's
/// for the sites whose protected video the bridge plays, as CEF's tabs send them. `frameURLString` is the requesting
/// frame's address. Set before the engine starts; runs on the main thread for every request.
+ (void)setUserAgentProvider:(NSString *_Nullable (^)(NSString *urlString, NSString *frameURLString))provider;
/// What the app's scripts in pages install by: the protected video bridge's setting, the origins it also serves
/// for testing and Safari's user agent. Every renderer gets them, also after a change.
+ (void)setProtectedVideoBridge:(BOOL)on
                    testOrigins:(NSArray<NSString *> *)testOrigins
                safariUserAgent:(NSString *)safariUserAgent;
/// Records a performance trace of every process (Help ▸ Record Trace), as CEF's tracing does; NO when one runs.
+ (BOOL)beginTracingWithCategories:(NSString *)categories;
/// Ends the trace and writes it to `path`; `completion` runs on the main thread once the file is written.
+ (BOOL)endTracingToPath:(NSString *)path completion:(void (^)(void))completion;
/// Sets cookies imported from another browser in a profile (`profilePath` nil: the default one), as CEF's cookie
/// manager does. Each holds url, domain (empty for a host-only cookie), name, value, path, expires (microseconds
/// since 1601), secure, httpOnly and sameSite (0 none, 1 lax, 2 strict). Returns how many were accepted.
+ (NSInteger)importCookies:(NSArray<NSDictionary<NSString *, id> *> *)cookies
               profilePath:(nullable NSString *)profilePath
                 ephemeral:(BOOL)ephemeral;
/// Every cookie of a profile, for a page that moves to WebKit, as CEF's cookie visitor reports them: name, value,
/// domain, path, secure, httpOnly, hasExpires, expires (microseconds since 1601) and sameSite
/// (`cef_cookie_same_site_t`). `completion` runs on the main thread, with none when the profile is not loaded.
+ (void)copyCookiesOfProfilePath:(nullable NSString *)profilePath
                       ephemeral:(BOOL)ephemeral
                      completion:(void (^)(NSArray<NSDictionary<NSString *, id> *> *cookies))completion;
/// Battery saver: every page draws at most 30 frames a second while it is on, as CEF's pages do.
+ (void)setBatterySaverActive:(BOOL)active;
/// The folder downloads and saved pages go to, in every profile, as CEF's tabs save them (Settings ▸ Downloads).
+ (void)setDownloadDirectory:(NSString *)path;
/// The built-in blocker: YES when a page's request should not load. `sourceURLString` is the address of the frame
/// that asked (nil when it is not on the web), `documentURLString` the page's, `resourceType` numbers resources as
/// CEF's `cef_resource_type_t` does. Set before the engine starts; runs on the main thread for every request.
+ (void)setRequestFilter:(BOOL (^)(NSString *urlString,
                                   NSString *_Nullable sourceURLString,
                                   NSString *documentURLString,
                                   NSInteger resourceType))filter;
@end

#ifdef __cplusplus
extern "C" {
#endif

/// Runs the process on Chrome's framework, start to quit. `ready` runs on the main thread once Chrome's
/// browser process is up, where CEF would report its context initialized.
typedef int (*BrowserChromeEngineMainFunction)(int argc, const char *_Nonnull *_Nonnull argv, void (^ready)(void));

#ifdef __cplusplus
}
#endif

NS_ASSUME_NONNULL_END

#endif  // OPENARC_BROWSER_CHROME_ENGINE_H_
