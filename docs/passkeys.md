# Passkeys on macOS

`BrowserEngineChoice.hasBrowserPasskeyEntitlement` checks `com.apple.developer.web-browser.public-key-credential` on the signed running process using `SecTaskCopyValueForEntitlement`.

Without a true value, both macOS interfaces include five `WebAuthenticationICloudKeychainFor…` entries in the Chrome engine's `--disable-features` list. When the entitlement is true, OpenArc omits those five entries.

Chromium defaults and system authorization still determine availability. This check does not change provisioning or WebKit behavior. See [releasing.md](releasing.md) for the local keychain group.

Before claiming support, inspect the signed app with `codesign -d --entitlements - <app>` and verify registration and sign-in with iCloud Keychain in an isolated profile.

## Through Google Chrome

Apple gives that entitlement only to browsers it approved. Until OpenArc has it, the passkeys of iCloud Keychain and of password managers such as 1Password are used through the Google Chrome installed on the Mac.

- **Setting:** Settings ▸ Passwords ▸ Passkeys (`browser.passkeys.throughChrome`), on by default. Without Google Chrome it is off, and the row offers to get it. A change, or Chrome being installed or removed, applies to pages loaded after it.
- **Sign in:** OpenArc looks for its own passkey of the site first, without asking the person (`-hasPasskeyForRelyingParty:credentialIDs:`). With one, the engine's sheet opens, and its "Use a different passkey" opens Chrome's window. Without one, Chrome's window opens at once.
- **New passkey:** Chrome's window. When the person closes it, OpenArc offers to save the passkey itself, on this Mac.

How it works:

- `Sources/Shared/BrowserPasskeyBridgeScript.h` runs in main frames and posts the page's `navigator.credentials.create` and `get` over the page bridge's channel `passkeys` (`docs/chrome-engine.md`). It needs an engine with `+setPasskeyBridge:`; with an older one nothing changes.
- `Chromium/engine/patches/other-passkeys.patch` gives the engine's sheets the other passkeys while the page's `offersOtherPasskeys` is on. For a site that lists its passkeys it also shows the sheet before Touch ID, which has no such button. It names this browser's own passkeys "Your OpenArc profile", not "Your Chrome profile". An engine without these calls sends every request to Chrome's window.
- `BrowserGPUIPasskeys` takes one request at a time in the whole app. The site is the address the browser reports for the frame, never one the script names.
- `BrowserChromePasskeyWindow` starts Chrome with an empty temporary profile over `--remote-debugging-pipe`, opens a small file of the site (`/robots.txt`), asks there and deletes the profile. The person's own Chrome is left alone and no extension is installed.
- Chrome disclaims OpenArc when it starts (`responsibility_spawnattrs_setdisclaim`), so macOS checks Chrome's own permission.
- The request runs in a popup window: Chrome gives iCloud Keychain no window in an app window (`--app`) and then offers only phones, security keys and its own profile. The profile sets `webauthn.create_in_icloud_keychain`, and a new passkey that would not sync is refused, because the profile is deleted.

Autofill (conditional) and silent requests, frames inside a page, requests for a security key, and pages without focus or never touched stay with the engine. When Chrome cannot open the site's page, the engine asks instead.
