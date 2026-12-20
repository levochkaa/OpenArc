# Protected video on macOS

The Mac shell uses WebKit for FairPlay playback. OpenArc's Chromium build includes Widevine, but OpenArc lacks the VMP signature some license servers require. A service that requires Widevine and rejects this browser may also lack a FairPlay player. Moving that site to WebKit cannot guarantee playback.

## WebKit pages

The shell's `engine/site_engines.rs` supplies settings to `CorePageEnginePolicy` in `Core/openarc-core/src/page_engine.rs`.

- A saved rule for the site takes precedence where site rules apply. View ▸ Open Page in WebKit and Open Page in Chromium save that choice. Settings ▸ Advanced ▸ Protected Video ▸ Forget Website Choices clears the rules and remembered sites.
- With Move protected video to WebKit enabled, streaming sites, including Spotify, Netflix and Disney+, and sites already recorded for protected video open in WebKit. Turning this off leaves them on the ordinary engine unless a site rule applies.
- The Mac's Protected Video ▸ Engine picker still stores a preference. The shell passes `plays_protected_media_in_chromium: false` regardless of that preference. The earlier AppKit window used native FairPlay bridges for audio and video in Chromium. GPUI has no host for those bridges or for the prompt that followed a playback failure. The renderer scripts alone cannot provide playback.
- `ui/window/engine_switch.rs` reapplies site rules to live tabs. An app-initiated load can switch either way. Navigation from inside a page can switch to WebKit. See [switching engines](engine-switching.md).

## Sign-in

Chromium and WebKit keep separate cookie stores. Before a tab moves from Chrome to WebKit, `engine/switching.rs` checks the source profile and destination, reads navigation history and uses `openarc_core::engine_cookies` to identify relevant sign-in domains. The old page remains visible until the transfer finishes or three seconds elapse. A closed tab or a different source page cancels the move. Local storage stays with the original engine, so a site may ask the person to sign in again.
