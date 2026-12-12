// Sites' notifications on Windows and Linux: Chrome hands them to the GPUI shell, which posts them as the system's
// own under OpenArc's name and icon (openarc_embed.h, oa_chrome_more_events), instead of its own popups in the
// screen's corner. A shell that takes none (an older one) leaves them to Chrome's message center.
#ifndef OPENARC_EMBED_NOTIFICATIONS_H_
#define OPENARC_EMBED_NOTIFICATIONS_H_

#include <stdint.h>

#include "openarc/openarc_embed.h"

namespace openarc::embed {

// Puts OpenArc's notification bridge in Chrome's place (openarc_engine_hooks.h, g_notification_bridge). Called
// before Chrome starts.
void InstallNotificationBridge();

void SetMoreEvents(const oa_chrome_more_events* events);
// For a shell without OA_CHROME_SHELL_V14, copy at most the v12 prefix.
void SetLegacyMoreEvents(const oa_chrome_more_events* events);
// The shell's table as SetMoreEvents copied it; members past its `size` are null.
const oa_chrome_more_events& MoreEvents();
void ClickNotification(uint64_t notification, int button);
void CloseNotification(uint64_t notification, bool by_user);

// The page asks to be shown: true when the shell takes it (version 11's page_activate).
bool ReportPageActivate(oa_chrome_page_id page);

// The page's security level changed (oa_chrome_more_events' security_changed).
void ReportSecurityChanged(oa_chrome_page_id page, const char* url, int level);

// Chrome is about to show the window of the page's Developer Tools: true when the shell takes it
// (oa_chrome_more_events' devtools_will_show).
bool ReportDevToolsWillShow(oa_chrome_page_id page, uint64_t window);

}  // namespace openarc::embed

#endif  // OPENARC_EMBED_NOTIFICATIONS_H_
