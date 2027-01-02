# iOS TestFlight

The iOS and iPadOS app ships through TestFlight. The Mac app keeps its own channel, see [releasing.md](releasing.md).

## One-time setup

- An app record in App Store Connect for the app's bundle ID, `com.levochkaa.OpenArc`. The public API cannot create one: App Store Connect > Apps > + > New App, platform iOS, name `OpenArc`, primary language English (U.S.), bundle ID `com.levochkaa.OpenArc`, SKU `OpenArc`.
- The bundle ID on the developer portal with the Sign in with Apple capability and the Default Web Browser managed capability (Additional Capabilities tab), which `Support/OpenArciOS.entitlements` declares. Apple assigns Default Web Browser to the account on request; the App Store Connect API cannot turn managed capabilities on, and Xcode refuses a profile without it.
- An Apple Distribution certificate with its private key in the login keychain. Xcode's automatic signing makes the App Store provisioning profile.
- The Paid Apps or Free Apps agreement accepted in App Store Connect > Business. Uploads fail without it.
- An App Store Connect API key with the Admin or App Manager role, exported in the shell:

  ```bash
  export OPENARC_ASC_KEY_ID=...
  export OPENARC_ASC_ISSUER_ID=...
  export OPENARC_ASC_KEY_PATH=/path/to/AuthKey_KEYID.p8
  ```

## Uploading a build

```bash
./script/ios_testflight.sh
```

The script:

1. Generates the project and reads the bundle ID and `MARKETING_VERSION` from the `OpenArciOS` Release settings. The signing team is the one that owns the bundle ID, or `DEVELOPMENT_TEAM`. The version follows the rule in [releasing.md](releasing.md): TestFlight builds between App Store releases keep one version and raise only the build number.
2. Takes the next build number from App Store Connect: one above the highest iOS build of any version, and at least `CURRENT_PROJECT_VERSION` from `project.yml`. It passes the number to `xcodebuild` and leaves `project.yml` unchanged, since the Mac app's Sparkle updates count their own build numbers. `--build-number N` sets it by hand.
3. Archives `OpenArciOS` in Release for `generic/platform=iOS` with automatic signing. `-allowProvisioningUpdates` and the API key let Xcode create or refresh the profile.
4. Exports with the `app-store-connect` method and the `upload` destination, which sends the build to App Store Connect with the same key and uploads its symbols.
5. Creates the internal TestFlight group `Internal` if it is missing and adds the team's Account Holder and Admins to it. `--group`, `--tester EMAIL` and `--no-admins` change that.
6. Waits for App Store Connect to process the build, then adds it to the group, which makes it available in the TestFlight app.

Logs, the archive and the export options land in `.build/ios-testflight/<version>-<build>/`. `--archive-only` stops after exporting an `.ipa` there; `--no-wait` stops after the upload.

`script/asc_api.py` is the App Store Connect API client the script uses. It signs its ES256 token with `openssl` and reads the key only from the environment. It also answers ad-hoc questions, for example `python3 -I script/asc_api.py build-status com.levochkaa.OpenArc 0.3.1 5`.

## Review answers in the build

`Support/OpenArciOS-Info.plist` sets `ITSAppUsesNonExemptEncryption` to `false`: the app uses only the encryption built into the system (HTTPS, the keychain), so builds need no export compliance answer. Its purpose strings cover what websites can request through WebKit: camera, microphone, location while in use, and saving images and videos to Photos. `Sources/BrowseriOS/Resources/PrivacyInfo.xcprivacy` declares the required-reason APIs the app calls: `UserDefaults` and file attributes inside its container.

## Testers

Internal testers are App Store Connect users of the team; each one gets an email invitation and installs builds from the TestFlight app. External testers need a group of their own, the Test Information page filled in (description, feedback email, contact and sign-in details) and Beta App Review of the first build of each version.

`python3 -I script/asc_api.py external-build com.levochkaa.OpenArc Public BUILD_ID --whats-new "..."` gives a build to external testers. It fills the Test Information page and copies the Beta App Review contact and notes from the App Store review details when they are empty, creates the external group with a public link if it is missing, adds the build and submits it for Beta App Review, then prints the public link. The build ID is the one `build-status` prints. Testers can install once Beta App Review approves the build.

## Tips

Settings ▸ Support OpenArc sells four consumables, `openarc.tip.small`, `medium`, `large` and `huge` (`BrowserMobileTipJar`). They unlock nothing. App Store Connect has their prices, their names in every language of the app and the review screenshot; the app shows the store's prices and names of its own, since the store's come in the system's language and not the one chosen for the app.

- Apple reviews the first in-app purchases only together with an app version: put all four into its review submission (`reviewSubmissionItems` with `inAppPurchaseVersion`, or In-App Purchases and Subscriptions on the version's page). Until they are approved, only TestFlight and development builds get them, and the App Store's build says that tips are not available.
- They need the Paid Apps agreement, with a bank account and tax forms, active in App Store Connect > Business.
- Call them tips. Guideline 3.1.1 allows tipping the developer through in-app purchase, while a donation reads as charity fundraising, which has rules of its own.
- A simulator gets the products from the App Store without signing in; buying needs a Sandbox account. The tests buy from `Tests/OpenArciOSTests/Tips.storekit`.

## App Store listing

Keep each draft localization in sync with `fastlane/metadata/<locale>`. Keywords and image files are private and ignored by git. Keep the keyword list in each locale’s `keywords.txt` and the screenshot copy and order in `script/appstore/captions.json`. Primary category Productivity, secondary Utilities. The age rating answers "unrestricted web access", which every browser must. China mainland is left out of availability, since it needs an ICP filing.

Run `python3 script/check_localizations.py` from the repository root to compare the app and store locales, string keys, format specifiers and metadata lengths. It also reads the GPUI shell: a key the shell asks for must exist, and no text a person reads may be written as a literal under `Desktop/openarc-shell/src/ui` (the script's docstring lists what it looks at and where the exceptions go). Add `--keywords` in the checkout with the private files. The app follows system language preferences until a user picks App Language in General on desktop or in Settings on mobile. Relaunch after changing it. Voice Search is independent.

Capture the iPhone 17 Pro Max (1320×2868), unfolded iPhone Duo (2853×2007) and iPad Pro 13-inch (2752×2064) in landscape for the last two. Use a demo profile with public sites, a normalized status bar and the default sign-in screen. The debug-only `--show-sync-server` option must be off. Wait for the page and images to load. Check that the blocker sheet shows Adaptive Dark Mode and the account sheet offers email as a button.

Place the source PNGs in `fastlane/screenshot-sets/raw/<locale>/<device>/<file>.png` using the device and file names in the caption catalog. Device-only folders under `raw` hold shared captures with no translatable controls. Localized captures take precedence. Generate the JPEGs from the repository root, passing one or more App Store locales.

```sh
source script/xcode_env.sh
mkdir -p .build/appstore
xcrun swiftc -swift-version 6 -O script/appstore/compose.swift \
  Sources/Browser/BrowserImageThumbnailer.swift -o .build/appstore/compose
.build/appstore/compose script/appstore/captions.json \
  fastlane/screenshot-sets/raw fastlane/screenshots en-US ru
```

Keep Spaces first and the ad blocker third on iPhone, iPhone Duo, and iPad. Leave the Search Results creative asset empty so the store can show screenshots. The product page header is independent. App Store Connect wants PNG or JPEG without an alpha channel.

The App Privacy answers cannot be set through the API. Without an account the app collects only the [anonymous usage count](usage-marks.md): Product Interaction, for analytics, not linked to the user. With a sync account it collects, linked to the user and only for app functionality: email address, user ID, browsing history (the addresses and titles of synced tabs), and other user content (Space and folder names).
