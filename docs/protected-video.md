# Protected video

Chromium in OpenArc is built with Widevine, and the component updater downloads the Widevine CDM into the profile, but the app has no VMP signature (the `.sig` files Google issues to licensed browsers). License servers that check the browser, such as the big streaming services', refuse its license requests, so playback fails at license time rather than when the page asks for the key system. Sites that need DRM play through Apple's FairPlay instead, in one of two ways.

Settings › Advanced › Protected Video › Engine picks the first: Chromium (FairPlay), the default, keeps the sites the FairPlay bridges serve in Chromium; WebKit turns the bridges off and opens those sites in WebKit (`browser.settings.playsProtectedMediaInChromium`, on unless stored off, so an earlier explicit choice stays). WebKit is the fallback either way: streaming sites without a bridge open there, and a page whose protected video fails in Chromium moves there or offers to (Move protected video to WebKit, below). The row is the Mac's: Windows and Linux have no FairPlay, and their Settings show no such row.

Google signs the Widevine CDM (`libwidevinecdm.dylib`), not us. Under a Developer ID build's hardened runtime, library validation rejects it and every `createMediaKeys` call for `com.widevine.alpha` fails with "CreateCdmFunc not available" (debug builds lack hardened runtime and skip this). The CDM runs in a utility process launched by the Chrome engine from `OpenArc Helper (Aperitif).app`, or from `OpenArc Helper.app` when Chromium's Aperitif helpers are absent; renderers and the GPU process use separate helpers. `script/sign_release_app.sh` grants `com.apple.security.cs.disable-library-validation` only to those two helpers via `Support/OpenArcHelper-Utility.entitlements`, leaving library validation enabled on renderers. Sites whose license servers do not check the VMP signature can then play Widevine in Chromium.

## WebKit pages

A tab can render in WebKit (`BrowserWebKitPage`, a `WKWebView`), which plays FairPlay-protected video like Safari. `BrowserTabController` stores the WebKit page in `TabRecord.peerPage` just like a Chrome engine page, so the model, sidebar, Split View, and cross-window tab moves treat both as one tab type.

- `BrowserPageEnginePolicy` picks the engine by site: a rule the user saved wins; then the FairPlay bridges keep their sites in Chromium while Engine is Chromium (FairPlay); otherwise sites with protected video open in WebKit while Settings › Advanced › Protected Video › Move protected video to WebKit is on (the default). Those are sites whose protected video failed in Chromium before (`protectedVideoSites`, by origin) and, as a fast path, known streaming sites (`streamingDomains`, https, subdomains included): in Chromium they would first load, ask for a license and fail, which takes seconds and may show the site's error page.
- Typed, restored, and app-opened URLs pick their engine. A Chromium page following a link or redirect to a WebKit site switches to WebKit (`chromePage:movesToWebKitURLString:`); links inside a WebKit page stay in WebKit. Switching closes the old page and loads the URL in the new engine; Back from the first page returns to the previous engine's URL (`engineBackURL`).
- View › Open Page in WebKit / Open Page in Chromium switches the shown page and saves a rule for its site. Settings › Forget Website Choices removes the rules. Changing a setting or a rule moves open pages (`reapplyEnginePolicy`).
- WebKit pages keep one persistent `WKWebsiteDataStore` per profile (an identifier derived from the profile's data path), none in private windows. They use Safari's user agent, open popups as tabs, report media to the sidebar through an injected observer, and support find, zoom, mute, print, snapshots and Picture in Picture. The profile's extensions run there too, without their toolbar buttons and popups ([extensions-webkit.md](extensions-webkit.md)). Not in WebKit: password autofill, Chromium's site settings, translation and DevTools docking (Web Inspector opens from the context menu).

### When protected video fails in Chromium

`kProtectedMediaObserverScript` in the renderer watches the page's Encrypted Media Extensions calls for Widevine, PlayReady and FairPlay and reports the first failure, with its reason (`BrowserProtectedMediaFailure`). Chromium installs the secure-context EME interfaces after the script runs, so it wraps `MediaKeySystemAccess`, `MediaKeys`, `MediaKeySession` and `setMediaKeys` when the first object of each kind reaches the page.

- `access`: `createMediaKeys` failed, or `requestMediaKeySystemAccess` refused the key system and no request for a protected key system succeeded within 3 seconds (players probe several configurations, and some are refused);
- `request`: `generateRequest` failed;
- `license`: `update` refused the license;
- `license-timeout`: a license request, or an element waiting for a key, got no usable key in 15 seconds while an element plays with those keys: the license server refused the page's request;
- `key-error`, `output-restricted`: a key's status is `internal-error`, or every key's is `output-restricted`;
- `media-keys`, `playback`: `setMediaKeys` failed, or an element with keys failed to decode.

A report needs a video on the page, now or within 3 seconds, and a usable key ends the watch, as Chromium plays that page. Pages without protected video never report, and neither do pages that only probe for a key system: no element plays with their keys.

`BrowserPageEnginePolicy.protectedMediaAction` decides, and logs, what the report does. Nothing, when the FairPlay bridge serves the site (it refuses Widevine on purpose), the site has a rule, or the user answered its prompt this run. Otherwise, with Move protected video to WebKit on, the page moves to WebKit and its site joins `protectedVideoSites`, so its other open pages move too. With the setting off, a prompt over the page offers Open in WebKit (saves a rule), Stay on Page (not asked again until quit) or Don't Ask Again (saves a Chromium rule). Private windows save no rules or sites. Settings › Forget Website Choices clears both. A site that has only Widevine plays in neither engine; View › Open Page in Chromium takes it back and saves a rule.

### Sign-in

Chromium and WebKit keep separate cookies. When a tab moves from a Chromium page to WebKit, `BrowserTabController` reads the cookies of the profile the Chromium page used (`copyCookiesOfProfilePath:ephemeral:completion:`) on the target's registrable domain, the domains its site signs in on (`BrowserEngineCookieTransfer.signInDomains`, such as amazon.com for Prime Video) and those of sign-in pages in the tab's history (an `accounts.` or `login.` host, a `/signin` or `/oauth` path), and adds the ones WebKit's store lacks, by name, domain and path, before the WebKit page loads (3 seconds at most). A cookie WebKit has stays, so a sign-in made in WebKit is not replaced. Host-only and domain cookies, expiry, Secure, HttpOnly and SameSite carry over (`BrowserChromiumCookie`); an unspecified SameSite stays unset, as WebKit treats it like Safari. A private window copies from its ephemeral context into WebKit's ephemeral store. Local storage does not move, so sites that keep their session there still ask to sign in.

## FairPlay bridges in Chromium

Settings › Advanced › Protected Video › Engine › Chromium (FairPlay), the default, keeps Spotify (`open.spotify.com`), Netflix (`www.netflix.com`) and Disney+ (`www.disneyplus.com`) in Chromium, with extensions. Choosing WebKit there turns the bridges off. The bridges are the AppKit interface's (`BrowserTabController`); the GPUI shell has none, so it opens these sites in WebKit whatever the choice (`engine/site_engines.rs`).

### Spotify: audio

The renderer installs `kFairPlayBridgeScript` in that page's main world; it asks the browser whether the bridge is on (`hello` → `config`) before answering key system requests. When on:

1. `requestMediaKeySystemAccess` grants `com.apple.fps` with keys of the script's own and refuses Widevine and PlayReady, so the player picks FairPlay, as on Safari.
2. When the element with those keys gets an HLS playlist in a `data:` address with an `skd://` key, the playlist and the license server certificate go to `BrowserFairPlayAudioBridge` in the browser process, which plays it with `AVPlayer` and `AVContentKeySession`.
3. Each key request's SPC goes to the page as the session's `message`; the page's own code fetches the license and calls `update`, whose CKC goes back to the key session.
4. The element reports the native player's time, duration and state, so the page's controls, the media observer, the sidebar's mini player and the media keys work as usual. Tab mute mutes the native player.

### Netflix and Disney+: video

These sites must see Safari. The Chrome engine's loader factory (`setUserAgentProvider:`) sends the sites' requests with Safari's user agent and without client hints. While the switch is on (propagated to each renderer at process start), `kProtectedVideoBridgeScript` runs in the top document and sets `navigator` to Safari's user agent and vendor. It also replaces `MediaSource`, `SourceBuffer`, and the state of media elements backed by that MediaSource:

1. Appended fragments go to the browser over the page bridge (`openarc/page_bridge.mojom`). `BrowserProtectedVideoBridge` gives each element a `BrowserProtectedVideoPlayer`: each SourceBuffer parses with AVFoundation's stream parser (`AVStreamDataParser`, called by name), and the samples join a video or audio lane, which answers buffered ranges, `remove`, the timestamp offset and the append window.
2. The lanes feed an `AVSampleBufferDisplayLayer` and an `AVSampleBufferAudioRenderer` on one synchronizer: from the sync sample before a seek target, frames before it decoded but not shown. The player stalls when data runs out and resumes with a second ahead, and ends after `endOfStream`. The element reports time, ready state, size, rate, volume and the usual events.
3. Init data the parser finds in an encrypted fragment reaches the element as an `encrypted` event (`sinf`). `generateRequest` with `sinf` or `cenc` (a FairPlay `pssh`, key IDs from its `fkri` boxes) goes to one `AVContentKeySession`; each key's SPC, made with the page's server certificate, goes to the page as `message` (one bare SPC at a time, or a JSON list for `com.apple.fps.3_0`), and `update` returns the license. Keys from licenses are attached to each encrypted sample with `AVSampleBufferAttachContentKey`.
4. The page reports the element's box in CSS pixels; the view with the layer sits over the page view at that place, above it in the host view, and lets clicks through. Its layer blends with the page in screen mode: the player behind it is black, so the video shows there, and the site's controls and subtitles, drawn bright, show over it. Dark scrims over the video are lost, and light panels tint with the video.

Not yet: Picture in Picture for bridged video, the page's dropped-frame counts.

### On the Chrome engine

The Chrome engine renderer installs the scripts from `Sources/Shared` (`BrowserFairPlayBridgeScript.h`,
`BrowserProtectedVideoBridgeScript.h`, `BrowserProtectedMediaObserverScript.h`), which talk to
`BrowserFairPlayAudioBridge` and `BrowserProtectedVideoBridge` over the page bridge
([chrome-engine.md](chrome-engine.md)).

### Testing without an account

`defaults write com.levochkaa.OpenArc browser.debug.protectedVideoTestOrigins -array "http://localhost:8765"` makes the video bridge serve a local origin, so a Media Source test page with clear fragmented MP4 runs through the native player. Netflix's title pages, signed out, play their trailers as plain MP4, but their DRM check sends a `cenc` request, which shows that the certificate and SPC steps work.

Logs: the `FairPlay` and `ProtectedVideo` categories of the `com.levochkaa.OpenArc` subsystem (`log show --info --predicate 'category == "ProtectedVideo"'`). The page sees a media error when playback fails.
