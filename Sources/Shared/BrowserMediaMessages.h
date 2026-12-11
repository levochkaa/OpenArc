#ifndef OPENARC_SHARED_BROWSER_MEDIA_MESSAGES_H_
#define OPENARC_SHARED_BROWSER_MEDIA_MESSAGES_H_

namespace shared {

// The app's preferences, which the page bridge reads for the protected video bridge's switch.
inline constexpr char kAppPreferencesDomain[] = "com.levochkaa.OpenArc";
inline constexpr char kProtectedMediaPreference[] = "browser.settings.playsProtectedMediaInChromium";
// Extra origins the video bridge serves, for testing it with local pages.
inline constexpr char kProtectedVideoTestOriginsPreference[] = "browser.debug.protectedVideoTestOrigins";

}  // namespace shared

#endif  // OPENARC_SHARED_BROWSER_MEDIA_MESSAGES_H_
