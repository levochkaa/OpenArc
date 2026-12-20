# Protected video on macOS

Settings ▸ Advanced ▸ Protected Video has one Engine picker in the macOS GPUI shell.

- **Chromium → WebKit** (default) keeps Spotify, Netflix and Disney+ in Chromium with extensions. Other known streaming sites such as Prime Video open directly in WebKit. A native player failure or a supported encrypted-media failure on another site moves the page to WebKit and remembers its origin.
- **Chromium (FairPlay)** uses the same native players without automatic moves, including for previously recorded failures.
- **WebKit** opens known streaming sites and recorded origins in WebKit. Extensions from Chromium do not run there.

A manual site choice takes priority. Forget Website Choices clears explicit choices and remembered failures. Private failures stay in memory until the last private window closes. The picker reads the two existing preferences. Disabling automatic moves selects Chromium even on an older profile with both switches off. Choosing a mode reapplies the rules to open tabs. A page that stays in the same engine gets updated renderer scripts on its next load.

## Playback

Only a process running Chromium configures its renderer. The Chrome page delegate forwards top-level messages from the supported origins to the app's per-frame `BrowserGPUIFairPlay` host. Spotify uses an AVPlayer. The video bridge feeds media fragments to AVFoundation and positions video above the page. The service exchanges license requests with its license server. Browser replies are addressed to the originating frame and site. Players follow tab visibility and mute changes and stop on document teardown, renderer exit or page close.

The shell uses `CorePageEnginePolicy` to filter failures. A capability probe on a bridged site does not trigger a move. A failure reported by its native player does. A service may have no FairPlay player or reject a license request in either engine. See [switching engines](engine-switching.md).

## Sign-in

Chromium and WebKit keep separate cookie stores. Before a tab moves from Chrome to WebKit, `engine/switching.rs` checks the source profile and destination, reads navigation history and uses `openarc_core::engine_cookies` to identify relevant sign-in domains. The old page remains visible until the transfer finishes or three seconds elapse. A closed tab or a different source page cancels the move. Local storage stays with the original engine, so a site may ask the person to sign in again.
