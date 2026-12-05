// OpenArc's built-in blocker on Chrome's engine: a page's requests go past the app's filter (BrowserChromeEngine.h,
// setRequestFilter:) before they reach the network, as CEF's resource request handler sends them.
#ifndef OPENARC_CONTENT_BLOCKING_H_
#define OPENARC_CONTENT_BLOCKING_H_

#import <Foundation/Foundation.h>

namespace content {
class RenderFrameHost;
}
namespace network {
class URLLoaderFactoryBuilder;
}

namespace openarc {

// YES when the request should not load. `type` numbers resources as blink::mojom::ResourceType (and CEF) do.
using RequestFilter = BOOL (^)(NSString* _Nonnull url_string,
                               NSString* _Nullable source_url_string,
                               NSString* _Nonnull document_url_string,
                               NSInteger type);

// The app's filter; nothing is blocked until it sets one.
void SetRequestFilter(RequestFilter _Nullable filter);

// openarc_engine_hooks.h's g_url_loader_factory: puts the filter in front of a frame's loaders.
void ProxyURLLoaderFactory(content::RenderFrameHost* _Nullable frame,
                           bool navigation,
                           network::URLLoaderFactoryBuilder& builder);

}  // namespace openarc

#endif  // OPENARC_CONTENT_BLOCKING_H_
