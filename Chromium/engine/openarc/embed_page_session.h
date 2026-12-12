// A page's own DevTools protocol session on Windows and Linux (openarc_embed.h's page_devtools), what the agent
// socket and the page tools send their DevTools methods through, as the macOS layer's page_session.mm does.
// Based on Cra's page protocol session (https://github.com/VictorKildahl/cra, MIT License).
#ifndef OPENARC_EMBED_PAGE_SESSION_H_
#define OPENARC_EMBED_PAGE_SESSION_H_

#include "openarc/openarc_embed.h"

namespace content {
class WebContents;
}

namespace openarc::embed {

// Sends `method` with `params_json` to the page's DevTools agent; `done` gets the reply's "result" object as JSON,
// or NULL when the method failed or the page went, on the UI thread after the call returned.
void SendDevToolsMethod(oa_chrome_page_id page,
                        content::WebContents* contents,
                        const char* method,
                        const char* params_json,
                        void (*done)(void* context, const char* result_json),
                        void* context);

// The page closed: its session goes, answering what was still waiting with NULL.
void ForgetDevToolsSession(oa_chrome_page_id page);

}  // namespace openarc::embed

#endif  // OPENARC_EMBED_PAGE_SESSION_H_
