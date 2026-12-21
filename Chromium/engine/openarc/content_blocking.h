// OpenArc's built-in blocker on Chrome's engine: a page's requests go past the app's filter (BrowserChromeEngine.h,
// setRequestFilter:) before they reach the network, as CEF's resource request handler sends them, and those of the
// protected video bridge's sites take Safari's user agent (setUserAgentProvider:).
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
using ProfileRequestFilter = BOOL (^)(NSString* _Nonnull, NSString* _Nullable, NSString* _Nonnull, NSInteger,
                                      NSString* _Nullable);
void SetProfileRequestFilter(ProfileRequestFilter _Nullable filter);

// The user agent a request goes out with instead of Chrome's, without Chrome's client hints, or nil: Safari's for
// the video sites whose protected video the bridge plays. `frame_url_string` is the requesting frame's address.
using UserAgentProvider = NSString* _Nullable (^)(NSString* _Nonnull url_string, NSString* _Nonnull frame_url_string);
void SetUserAgentProvider(UserAgentProvider _Nullable provider);

// openarc_engine_hooks.h's g_url_loader_factory: puts the filter in front of a frame's loaders.
void ProxyURLLoaderFactory(content::RenderFrameHost* _Nullable frame,
                           bool navigation,
                           network::URLLoaderFactoryBuilder& builder);

}  // namespace openarc

#endif  // OPENARC_CONTENT_BLOCKING_H_
