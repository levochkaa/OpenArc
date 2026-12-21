// OpenArc's built-in blocker on Windows and Linux (openarc_embed.h's set_request_filter): a page's requests go past
// the shell's filter before they reach the network, as content_blocking.mm sends them on macOS.
#ifndef OPENARC_EMBED_CONTENT_BLOCKING_H_
#define OPENARC_EMBED_CONTENT_BLOCKING_H_

#include <stdint.h>

namespace content {
class RenderFrameHost;
}
namespace network {
class URLLoaderFactoryBuilder;
}

namespace openarc::embed {

// True when the request should not load. `source_url` is null when the requesting frame is no web page.
using RequestFilter = bool (*)(void* context,
                               const char* url,
                               const char* source_url,
                               const char* document_url,
                               int64_t type);

// The shell's filter; nothing is blocked until it sets one.
void SetRequestFilter(RequestFilter filter, void* context);
using ProfileRequestFilter = bool (*)(void*, const char*, const char*, const char*, int64_t, const char*);
void SetProfileRequestFilter(ProfileRequestFilter filter, void* context);

// openarc_engine_hooks.h's g_url_loader_factory: puts the filter in front of a frame's loaders.
void ProxyURLLoaderFactory(content::RenderFrameHost* frame, bool navigation, network::URLLoaderFactoryBuilder& builder);

}  // namespace openarc::embed

#endif  // OPENARC_EMBED_CONTENT_BLOCKING_H_
