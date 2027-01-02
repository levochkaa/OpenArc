# Usage marks

OpenArc counts the copies in use without knowing any of them. Once a UTC day, when the person uses the app, it sends
`POST https://api.openarcbrowser.app/v1/usage`:

```json
{"platform": "android", "version": "0.6.20", "day": "2027-01-06", "installWeek": "2027-01-04",
 "isNew": false, "isFirstOfWeek": true, "isFirstOfMonth": false}
```

The copy itself remembers the last day it reported, so it can say "my first mark this week" and the server needs no ID
to tell a copy it already counted. Two marks of one copy cannot be linked.

- **On by default, asked nowhere.** The switch is Anonymous Usage Count, in Settings ▸ Privacy on computers and
  Settings ▸ Privacy & Security on phones and tablets. While it is off, nothing is sent.
- **In use** means a window is active: on computers one has the keyboard, on phones and tablets one is on the screen.
  An app left open in the background for days sends nothing. The app looks at launch, when a window becomes active and
  every hour, and waits ten minutes after a mark the server did not take.
- **The core decides** what a mark says and when it is due: `Core/openarc-core/src/usage_mark.rs`. The apps post it and
  store the state it returns: `ui/usage_mark.rs` in the shell, `BrowserMobileUsageMarks` on iOS, `UsageMarks` on Android.
- **New** is a copy whose first mark comes within a day of its installation. A copy from before marks reports the week
  the system says it was installed and is not new.
- **Checks count nothing.** Debug builds, simulators, emulators, headless browsers and copies with a data folder or a
  suffix of their own send no marks. To check, name a server: `OPENARC_SYNC_BASE_URL` for the desktop and iOS,
  `adb shell setprop debug.openarc.usage http://…` for an Android debug build.

## On the server

`Backend/src/usage.rs` adds one to totals in `usage_counts` and keeps nothing else: `day`, `week`, `month` and `new` by
platform, `version` by version and `cohort` by week of installation. The last two are counted apart, so no row says which
copies have both. A day more than one off the server's is refused, and the copy tries again. Caddy must not log the
request, as the [privacy policy](https://openarcbrowser.app/privacy/) says the address is not written down:

```
log_skip /v1/usage
```

`OPENARC_REPO_HOST=user@server script/usage_counts.py marks` prints copies in use by day, week and month, new ones, how
many come back by week of installation, and versions. Weeks and months are calendar ones and add up from their days.
Downloads are counted apart ([releasing.md](releasing.md#counting-downloads)).

Anyone can send a made-up mark; each address has a limit, and the totals are estimates for us, not for accounting.

When a mark gets another field, change the privacy policy in every language, the App Privacy answers in App Store
Connect and `PrivacyInfo.xcprivacy` with it.
