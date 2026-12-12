// A page's getDisplayMedia() answered with the source OpenArc's picker chose (a screen, a window or a tab), shared by
// the macOS layer (chrome_page.mm) and the embedding layer on Windows and Linux (embed_page.cc). The stream keeps how
// to change its source, so while a tab is shared, another tab can be shared instead from its sidebar row: the app
// hears which tab each page shares and asks ShareTabInstead.
#ifndef OPENARC_DISPLAY_SHARE_H_
#define OPENARC_DISPLAY_SHARE_H_

#include <string>

#include "base/functional/callback.h"
#include "content/public/browser/media_stream_request.h"

namespace content {
class WebContents;
}

namespace openarc {

// `capturer` started, moved or stopped sharing a tab: `shared` is the tab now shared, or null once the page shares
// no tab (it stopped, or shares a screen or window).
using TabShareChanged = base::RepeatingCallback<void(content::WebContents* capturer, content::WebContents* shared)>;

// Where tab shares are reported. Set once, on the UI thread.
void SetTabShareObserver(TabShareChanged observer);

// Answers `request` of `capturer` with the source `media_id` names (DesktopMediaID's text: "screen:1:0",
// "window:9:0", "web-contents-media-stream://4:2"); an empty or unknown one refuses it, as Cancel does.
void AnswerDisplayMedia(content::WebContents* capturer,
                        const content::MediaStreamRequest& request,
                        const std::string& media_id,
                        content::MediaResponseCallback callback);

// The source text of `tab` for AnswerDisplayMedia, as a tab capture names it; empty when it has no page.
std::string TabCaptureID(content::WebContents* tab);

// Includes a screen or window, even when there is no tab to switch.
bool IsSharingDisplay(content::WebContents* capturer);

// Shares `tab` in place of the tab `capturer` shares now. False when it shares no tab, or `tab` is that tab or the
// capturer itself.
bool ShareTabInstead(content::WebContents* capturer, content::WebContents* tab);

}  // namespace openarc

#endif  // OPENARC_DISPLAY_SHARE_H_
