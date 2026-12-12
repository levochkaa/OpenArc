// Screen and tab sharing on Windows and Linux: a page's getDisplayMedia() goes to the GPUI shell's picker
// (oa_chrome_more_events' display_media_requested), which answers with display_media_answer: a screen, a window or
// one of its pages as a tab. While a page shares a tab, tab_share_changed tells the shell which, and
// page_share_tab_instead shares another tab in its place, from the tab's sidebar row (display_share.cc). A shell that
// takes no requests (an older one) leaves Chrome's own picker.
#ifndef OPENARC_EMBED_DISPLAY_SHARE_H_
#define OPENARC_EMBED_DISPLAY_SHARE_H_

#include <stdint.h>

#include "openarc/openarc_embed.h"

namespace openarc::embed {

// Sets the hooks. Called before Chrome starts.
void InstallDisplayShare();

void CancelDisplayRequests(oa_chrome_page_id page);
void AnswerDisplayMedia(uint64_t request, const char* media_id, oa_chrome_page_id tab);
bool ShareTabInstead(oa_chrome_page_id capturer, oa_chrome_page_id tab);

}  // namespace openarc::embed

#endif  // OPENARC_EMBED_DISPLAY_SHARE_H_
