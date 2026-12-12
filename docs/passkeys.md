# Passkeys on macOS

`BrowserEngineChoice.hasBrowserPasskeyEntitlement` checks `com.apple.developer.web-browser.public-key-credential` on the signed running process using `SecTaskCopyValueForEntitlement`.

Without a true value, both macOS interfaces include five `WebAuthenticationICloudKeychainFor…` entries in the Chrome engine's `--disable-features` list. When the entitlement is true, OpenArc omits those five entries.

Chromium defaults and system authorization still determine availability. This check does not change provisioning or WebKit behavior. See [releasing.md](releasing.md) for the local keychain group.

Before claiming support, inspect the signed app with `codesign -d --entitlements - <app>` and verify registration and sign-in with iCloud Keychain in an isolated profile.
