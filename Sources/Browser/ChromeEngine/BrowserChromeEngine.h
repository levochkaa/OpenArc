#ifndef OPENARC_BROWSER_CHROME_ENGINE_H_
#define OPENARC_BROWSER_CHROME_ENGINE_H_

// The contract between OpenArc and its Chrome engine: Chrome's own framework with OpenArc's layer
// linked in (Chromium/engine). The app never links the framework. It loads it at launch when the
// Chrome engine is chosen and reaches the layer by name (NSClassFromString, dlsym), so a bundle without the
// framework still runs, on WebKit or Ladybird. Chromium/engine/apply.sh copies this header into the Chromium
// tree, so both sides compile against the same declarations.

#import <AppKit/AppKit.h>

NS_ASSUME_NONNULL_BEGIN

@protocol BrowserPeerPage;

/// What a page tells its tab: a WebKit page, a Chrome engine page or a Ladybird page. The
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
@optional
/// The page's `securityLevel` may have changed: a certificate error, insecure content, or a Safe Browsing verdict.
- (void)webKitPageDidChangeSecurityState:(id)page;
@end

/// A page the tab controller shows. BrowserWebKitPage has these members as it is; a Chrome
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
/// Chrome's Cast dialog over the page, which lists and searches for devices to play it on.
- (void)cast;
/// The page's connection as Chromium's security_state::SecurityLevel numbers it: 0 none (not a web page), 3 secure,
/// 5 dangerous (a certificate error, on its warning page or after the person went on, insecure active content, a
/// Safe Browsing verdict), 6 warning (plain http, insecure passive content). A WebKit page reports the same numbers.
@property(nonatomic, readonly) NSInteger securityLevel;
@end

typedef void (^BrowserPrivateDownloadHandler)(NSDictionary<NSString *, id> *info);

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
/// A download this page started. Without a page, regular profiles
/// post OpenArcChromeProfileDownload on the main thread with the profile path as object and the
/// same info as userInfo. Only regular profiles include profilePath. `info` also holds id,
/// fileName, url, fullPath, receivedBytes, totalBytes, currentSpeed (bytes a second) and state, a
/// BrowserDownloadState raw value ("inProgress", "completed", "canceled" or "interrupted"). `insecure`
/// is YES while a file over plain http waits for the person's answer, `harmful` while one that could harm the
/// computer does; Chromium does not finish it before.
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
/// Captured once per private transfer. After its page closes, only this handler receives updates.
/// It must not retain the window or the private session.
@property(nonatomic, readonly, nullable) BrowserPrivateDownloadHandler privateDownloadHandler;
/// The window whose selection this page follows, or nil while its card is hidden.
/// Without this method the page follows its own window.
- (nullable NSWindow *)chromePageActivationWindow:(id)page;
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
/// The extension requested a panel on this page, after Chromium checked its options.
- (BOOL)chromePage:(id)page extensionPanel:(NSString *)url open:(BOOL)open contextual:(BOOL)contextual;
/// Present an extension's programmatic popup on this page without running its toolbar action.
- (void)chromePage:(id)page showActionPopup:(NSString *)urlString completion:(void (^)(BOOL shown))completion;
/// The page's getDisplayMedia(): the app shows its screen share picker. `completion` runs once on the main thread
/// with the DesktopMediaID string of the picked screen, window or tab (a tab's `tabCaptureID`), or nil when the
/// person cancelled.
- (void)chromePage:(id)page
    requestScreenShareForOrigin:(NSString *)origin
                     completion:(void (^)(NSString *_Nullable mediaID))completion;
/// The page's beforeunload kept it as its tab was closing (`closeRunningUnloadHandlers`): the tab stays.
- (void)chromePageDidCancelClose:(id)page;
/// A page that sizes itself to its content (`setAutoResizeMinSize:maxSize:`) took a new size.
- (void)chromePage:(id)page didAutoResizeToSize:(NSSize)size;
/// A link the page opens somewhere other than itself, before Chrome opens it as a tab: YES when the app opened it
/// (Peek for a shift-click, a small window for an Option-Command-click). `disposition` numbers as
/// Chromium's WindowOpenDisposition does.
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
/// What one of the app's scripts in a frame's main world posted over the page bridge: `channel` names the script ("forms", "protectedMedia", "fairPlay", "protectedVideo", "passkeys"),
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
/// The page's context menu on the Mac, before Chrome shows it: the items the app wants, in order, or nil for
/// Chrome's own menu. `context` describes what is under the pointer: `link`, `linkText`, `source` (an image's or a
/// player's address), `mediaType` ("image", "video", "audio" or ""), `selection`, `frameURL`, `pageURL`, the
/// numbers `x` and `y` (in the page's view), and the BOOLs `editable`, `misspelled`, `canUndo`, `canRedo`,
/// `canCut`, `canCopy`, `canPaste`, `canDelete`, `canSelectAll`, `canLoop`, `loop`, `canToggleControls`,
/// `controls`, `canGoBack` and `canGoForward`.
/// `chromeItems` are the items of Chrome's own menu, in its order, each with `key`, `group`, `title`, `type`
/// ("command", "check", "radio", "submenu", "separator", "title"), `enabled` and `checked`. A key is
/// "chrome:<name>" for one of Chrome's commands the layer names (back, forward, reload, savePage, print, viewSource,
/// inspect, openLinkNewTab, openLinkNewWindow, saveLinkAs, copyLinkLocation, openImageNewTab, openMediaNewTab,
/// saveImageAs, saveMediaAs, copyImage, copyImageLocation, copyMediaLocation, saveVideoFrameAs, copyVideoFrame,
/// pictureInPicture, cast, loop, controls, undo, redo, cut, copy, paste, pasteAndMatchStyle, delete, selectAll,
/// languageSettings, lookUp, emoji, exitFullscreen, and the Speech and Writing Direction submenus speech and
/// writingDirection), else "chrome:<command id>". `group` is "spelling",
/// "extension", "autofill", "services" (Speech, Writing Direction), "custom" or "".
/// Each returned item is one of: {"key": a chrome key, "title"?: the app's words for it}, Chrome's item (a named
/// command may be asked for even when Chrome's menu left it out); {"command": the app's id, "title", "enabled"?,
/// "checked"?}, the app's own, which comes back in `chromePage:performContextMenuCommand:`; {"separator": YES};
/// {"title", "items": [...]}, a submenu.
- (nullable NSArray<NSDictionary<NSString *, id> *> *)chromePage:(id)page
                                 contextMenuItemsForContext:(NSDictionary<NSString *, id> *)context
                                                chromeItems:(NSArray<NSDictionary<NSString *, id> *> *)chromeItems;
/// One of the app's own items of the page's context menu was chosen.
- (void)chromePage:(id)page performContextMenuCommand:(NSString *)command;
/// The page started, moved or stopped sharing a tab through getDisplayMedia: `sharedPage` is the engine's page now
/// shared, or nil once it shares no tab. The app offers Share This Tab Instead on the other tabs meanwhile.
- (void)chromePage:(id)page didShareTab:(nullable id)sharedPage;
/// The side the app docks the page's Developer Tools at: 0 right, 1 bottom, 2 left, 3 a window of their own. Docked
/// tools show their own close button, as Chrome's docked tools do.
- (NSInteger)chromePageDevToolsDockSide:(id)page;
/// Chrome is about to show the page's Developer Tools in `window`, a window of their own: the app docks it beside
/// the page now, before it is on screen. Chrome then orders it in and gives it the keyboard.
- (void)chromePage:(id)page willShowDevToolsWindow:(NSWindow *)window;
/// The person chose "Use a different passkey" (`offersOtherPasskeys`); the page's request ends with NotAllowedError
/// after this.
- (void)chromePageDidChooseOtherPasskeys:(id)page;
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
/// An image of the page at its own size, as PNG, fetched with the page's profile (Capture Image in the context
/// menu); nil when it does not load. `completion` runs on the main thread.
- (void)downloadImageAtURLString:(NSString *)urlString completion:(void (^)(NSData *_Nullable png))completion;
/// Fills a saved sign-in into the frame `frameID` named (an empty one is the main frame), only while the frame's
/// security origin matches `urlPrefix`, including its scheme and effective port.
- (void)fillPasswordInFrame:(NSString *)frameID
                  urlPrefix:(NSString *)urlPrefix
                   username:(NSString *)username
                   password:(NSString *)password;
/// Translates the page in place with Chrome's translate agent: 0 when it can't be (an internal address), 1 when
/// translation started, 2 when the page is already in `language`.
- (NSInteger)translateToLanguage:(NSString *)language;
- (void)revertTranslation;
/// 0: not translated, 1: translating, 2: translated.
@property(nonatomic, readonly) NSInteger translationState;
/// The page sizes itself to its content between these sizes (an extension's popup).
- (void)setAutoResizeMinSize:(NSSize)minSize maxSize:(NSSize)maxSize;
/// The page has beforeunload, pagehide or unload handlers to run before it closes.
@property(nonatomic, readonly) BOOL runsUnloadHandlersOnClose;
/// Closes the page as a tab closes in Chrome: its beforeunload may ask, then its pagehide and unload run. NO when
/// the page has no such handlers, and nothing happened: close it with `close`. YES when the page goes later; it
/// then reports `webKitPageDidRequestClose:`, or `chromePageDidCancelClose:` when its beforeunload kept it.
- (BOOL)closeRunningUnloadHandlers;
/// A content setting of the page's profile for a site (`urlString` empty: the profile's default). `kind` is the site settings' name for it (location, notifications,
/// clipboard, popups, sound, automaticDownloads, midi, windowManagement, localFonts, idleDetection,
/// autoPictureInPicture); values number as Chromium's ContentSetting does, -1 for
/// a kind the engine doesn't know.
- (NSInteger)contentSettingForURLString:(NSString *)urlString kind:(NSString *)kind;
/// Hands `json` to the app's script of `channel` in a frame (`frameID` nil: the page's own). With `urlPrefix`, only while the frame's address starts there.
- (void)deliverBridgeMessage:(NSString *)json
                     channel:(NSString *)channel
                     frameID:(nullable NSString *)frameID
                   urlPrefix:(nullable NSString *)urlPrefix;
/// Save Page As through Chrome's Save Page: `format` 0 saves the page with its files in a folder beside it, 1 a
/// single MHTML file, 2 the HTML alone. NO when Chrome did not start saving.
- (BOOL)savePageToPath:(NSString *)path format:(NSInteger)format;
- (void)setContentSetting:(NSInteger)value forURLString:(NSString *)urlString kind:(NSString *)kind;
/// The DesktopMediaID string that shares this page as a tab, for the screen share picker's answer; nil without a
/// page.
@property(nonatomic, readonly, nullable) NSString *tabCaptureID;
/// Shares `page` (an engine page) in place of the tab this page shares now. NO when it shares no tab, or `page` is
/// that tab or this page.
- (BOOL)shareTabInstead:(id)page;
/// Whether the page's profile keeps a passkey of the relying party: one of `credentialIDs`, or with none given any that
/// signs in without a username. Asks the person nothing. The caller checks that the page may use `relyingParty`.
- (BOOL)hasPasskeyForRelyingParty:(NSString *)relyingParty credentialIDs:(NSArray<NSData *> *)credentialIDs;
/// The passkey sheets of the page's own requests offer "Use a different passkey", which the app then asks for
/// (`chromePageDidChooseOtherPasskeys:`). Off again once it is chosen.
@property(nonatomic) BOOL offersOtherPasskeys;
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
/// Lets a download reported with `insecure` or `harmful` finish; cancelDownloadWithID: refuses it.
+ (void)acceptInsecureDownloadWithID:(NSString *)downloadID;
/// The user agent a page's request goes out with instead of Chrome's, without Chrome's client hints, or nil: Safari's
/// for the sites whose protected video the bridge plays. `frameURLString` is the requesting
/// frame's address. Set before the engine starts; runs on the main thread for every request.
+ (void)setUserAgentProvider:(NSString *_Nullable (^)(NSString *urlString, NSString *frameURLString))provider;
/// What the app's scripts in pages install by: the protected video bridge's setting, the origins it also serves
/// for testing and Safari's user agent. Every renderer gets them, also after a change.
+ (void)setProtectedVideoBridge:(BOOL)on
                    testOrigins:(NSArray<NSString *> *)testOrigins
                safariUserAgent:(NSString *)safariUserAgent;
/// Pages' passkey requests go to the app as bridge messages of the channel "passkeys", which answers through Google
/// Chrome (docs/passkeys.md). Every renderer gets it, also after a change.
+ (void)setPasskeyBridge:(BOOL)on;
/// Records a performance trace of every process (Help ▸ Record Trace); NO when one runs.
+ (BOOL)beginTracingWithCategories:(NSString *)categories;
/// Ends the trace and writes it to `path`; `completion` runs on the main thread once the file is written.
+ (BOOL)endTracingToPath:(NSString *)path completion:(void (^)(void))completion;
/// Sets cookies imported from another browser in a profile (`profilePath` nil: the default one). Each holds url, domain (empty for a host-only cookie), name, value, path, expires (microseconds
/// since 1601), secure, httpOnly and sameSite (0 none, 1 lax, 2 strict). Returns how many were accepted.
+ (NSInteger)importCookies:(NSArray<NSDictionary<NSString *, id> *> *)cookies
               profilePath:(nullable NSString *)profilePath
                 ephemeral:(BOOL)ephemeral;
/// Every cookie of a profile, for a page that moves to WebKit: name, value,
/// domain, path, secure, httpOnly, hasExpires, expires (microseconds since 1601) and sameSite
/// (Chromium's CookieSameSite). `completion` runs on the main thread, with none when the profile is not loaded.
+ (void)copyCookiesOfProfilePath:(nullable NSString *)profilePath
                       ephemeral:(BOOL)ephemeral
                      completion:(void (^)(NSArray<NSDictionary<NSString *, id> *> *cookies))completion;
/// Battery saver: every page draws at most 30 frames a second while it is on.
+ (void)setBatterySaverActive:(BOOL)active;
/// The folder downloads and saved pages go to, in every profile (Settings ▸ Downloads).
+ (void)setDownloadDirectory:(NSString *)path;
/// Resolve Downloads and Save Page on the main thread for each profile directory name
/// (for example, "Default"). Reinstall after a settings change to refresh open profiles.
+ (void)setDownloadDirectoryResolver:(NSString * (^)(NSString *profileDirectory))resolver;
/// The side the app docks Developer Tools at now (0 right, 1 bottom, 2 left, 3 a window of their own): the open
/// tools of its pages show their close button while docked.
+ (void)setDevToolsDockSide:(NSInteger)side;
/// The built-in blocker: YES when a page's request should not load. `sourceURLString` is the address of the frame
/// that asked (nil when it is not on the web), `documentURLString` the page's, `resourceType` numbers resources as
/// Chromium's blink::mojom::ResourceType does. Set before the engine starts; runs on the main thread for every request.
+ (void)setRequestFilter:(BOOL (^)(NSString *urlString,
                                   NSString *_Nullable sourceURLString,
                                   NSString *documentURLString,
                                   NSInteger resourceType))filter;
/// The requesting profile's directory name, nil for private browsing.
+ (void)setProfileRequestFilter:(BOOL (^)(NSString *urlString,
                                          NSString *_Nullable sourceURLString,
                                          NSString *documentURLString,
                                          NSInteger resourceType,
                                          NSString *_Nullable profile))filter;
@end

#ifdef __cplusplus
extern "C" {
#endif

/// Runs the process on Chrome's framework, start to quit. `ready` runs on the main thread once Chrome's
/// browser process is up.
typedef int (*BrowserChromeEngineMainFunction)(int argc, const char *_Nonnull *_Nonnull argv, void (^ready)(void));

#ifdef __cplusplus
}
#endif

NS_ASSUME_NONNULL_END

#endif  // OPENARC_BROWSER_CHROME_ENGINE_H_
