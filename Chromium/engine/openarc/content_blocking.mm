// OpenArc's built-in blocker on Chrome's engine. Chrome asks for the loaders of each frame's requests and of its
// child frames' navigations (patches/content-blocking.patch); a factory of OpenArc's sits in front of them and
// fails the requests the app's filter stops with ERR_BLOCKED_BY_CLIENT, as CEF's request handler cancels them
// (BrowserTabController.mm, ContentBlockingHandler). It decides the same way: the page's site decides whether the
// lists apply, and the frame that made the request is the site it comes from.

#import "openarc/content_blocking.h"

#include <optional>
#include <string>
#include <utility>
#include <vector>

#include "base/memory/self_deleting.h"
#include "base/strings/string_util.h"
#include "base/strings/sys_string_conversions.h"
#include "content/public/browser/browser_context.h"
#include "content/public/browser/global_routing_id.h"
#include "content/public/browser/render_frame_host.h"
#include "mojo/public/cpp/bindings/pending_receiver.h"
#include "mojo/public/cpp/bindings/pending_remote.h"
#include "mojo/public/cpp/bindings/remote.h"
#include "net/base/net_errors.h"
#include "net/http/http_request_headers.h"
#include "services/network/public/cpp/resource_request.h"
#include "services/network/public/cpp/self_deleting_url_loader_factory.h"
#include "services/network/public/cpp/url_loader_completion_status.h"
#include "services/network/public/cpp/url_loader_factory_builder.h"
#include "services/network/public/mojom/url_loader.mojom.h"
#include "url/gurl.h"
#include "url/origin.h"

namespace openarc {

namespace {

ProfileRequestFilter g_filter = nil;
UserAgentProvider g_user_agent = nil;

// blink::mojom::ResourceType's kMainFrame and kNavigationPreloadMainFrame: the page itself, never blocked.
constexpr int kMainFrameType = 0;
constexpr int kNavigationPreloadMainFrameType = 19;

bool IsWeb(const std::string& url) {
  return url.rfind("http", 0) == 0;
}

// The origin of a URL, as a request's initiator names it: `https://host:port`.
std::string OriginOfURL(const std::string& url) {
  const size_t scheme_end = url.find("://");
  if (scheme_end == std::string::npos) {
    return std::string();
  }
  const size_t host_end = url.find_first_of("/?#", scheme_end + 3);
  return host_end == std::string::npos ? url : url.substr(0, host_end);
}

class BlockingURLLoaderFactory : public network::SelfDeletingURLLoaderFactory {
 public:
  // `frame` is the frame whose requests these are: for navigations, the parent of the frame that navigates.
  BlockingURLLoaderFactory(mojo::PendingReceiver<network::mojom::URLLoaderFactory> receiver,
                           mojo::PendingRemote<network::mojom::URLLoaderFactory> target,
                           content::GlobalRenderFrameHostId frame,
                           bool navigation,
                           base::SelfDeletingPassKey key)
      : network::SelfDeletingURLLoaderFactory(std::move(receiver), key),
        target_(std::move(target)),
        frame_(frame),
        navigation_(navigation) {
    target_.set_disconnect_handler(base::BindOnce(&BlockingURLLoaderFactory::DisconnectReceiversAndDestroy,
                                                  base::Unretained(this)));
  }

  void CreateLoaderAndStart(mojo::PendingReceiver<network::mojom::URLLoader> loader,
                            int32_t request_id,
                            uint32_t options,
                            const network::ResourceRequest& request,
                            mojo::PendingRemote<network::mojom::URLLoaderClient> client,
                            const net::MutableNetworkTrafficAnnotationTag& traffic_annotation) override {
    if (ShouldBlock(request)) {
      mojo::Remote<network::mojom::URLLoaderClient>(std::move(client))
          ->OnComplete(network::URLLoaderCompletionStatus(net::ERR_BLOCKED_BY_CLIENT));
      return;
    }
    if (std::optional<std::string> agent = UserAgent(request)) {
      // As Safari's requests go out: its user agent, none of Chrome's client hints.
      network::ResourceRequest changed = request;
      std::vector<std::string> names;
      for (const auto& header : changed.headers.GetHeaderVector()) {
        const std::string name = base::ToLowerASCII(header.key);
        if (name == "user-agent" || name.starts_with("sec-ch-ua")) {
          names.push_back(header.key);
        }
      }
      for (const std::string& name : names) {
        changed.headers.RemoveHeader(name);
      }
      changed.headers.SetHeader(net::HttpRequestHeaders::kUserAgent, *agent);
      target_->CreateLoaderAndStart(std::move(loader), request_id, options, changed, std::move(client),
                                    traffic_annotation);
      return;
    }
    target_->CreateLoaderAndStart(std::move(loader), request_id, options, request, std::move(client),
                                  traffic_annotation);
  }

 private:
  // The site's own requests, and those of its pages: the requesting frame decides too, as on CEF.
  std::optional<std::string> UserAgent(const network::ResourceRequest& request) {
    if (!g_user_agent || !request.url.SchemeIsHTTPOrHTTPS()) {
      return std::nullopt;
    }
    content::RenderFrameHost* frame = content::RenderFrameHost::FromID(frame_);
    const std::string frame_url = frame ? frame->GetLastCommittedURL().spec() : std::string();
    @autoreleasepool {
      NSString* agent = g_user_agent(base::SysUTF8ToNSString(request.url.spec()), base::SysUTF8ToNSString(frame_url));
      if (agent.length == 0) {
        return std::nullopt;
      }
      return base::SysNSStringToUTF8(agent);
    }
  }

  // The engine updates a frame's URL after its page commits, while the new page's first requests may already be
  // here, so the request's initiator, which the page itself names, wins over a frame URL of another origin.
  bool ShouldBlock(const network::ResourceRequest& request) {
    if (!g_filter) {
      return false;
    }
    if (request.resource_type == kMainFrameType || request.resource_type == kNavigationPreloadMainFrameType) {
      return false;
    }
    if (!request.url.SchemeIsHTTPOrHTTPS() && !request.url.SchemeIsWSOrWSS()) {
      return false;
    }
    content::RenderFrameHost* frame = content::RenderFrameHost::FromID(frame_);
    if (!frame) {
      return false;
    }
    const std::string initiator = request.request_initiator ? request.request_initiator->Serialize() : std::string();
    const bool initiator_is_web = IsWeb(initiator);
    std::string source = frame->GetLastCommittedURL().spec();
    if (initiator_is_web && OriginOfURL(source) != initiator) {
      source = initiator;
    }
    std::string document = frame->GetOutermostMainFrame()->GetLastCommittedURL().spec();
    // A request of the page itself: its initiator is the page's origin.
    const bool from_main_frame = !navigation_ && !frame->GetParentOrOuterDocument();
    if (from_main_frame && initiator_is_web && OriginOfURL(document) != initiator) {
      document = initiator;
    }
    if (!IsWeb(document)) {
      return false;
    }
    @autoreleasepool {
      content::BrowserContext* browser = frame->GetBrowserContext();
      NSString* profile = browser->IsOffTheRecord() ? nil
          : base::SysUTF8ToNSString(browser->GetPath().BaseName().AsUTF8Unsafe());
      return g_filter(base::SysUTF8ToNSString(request.url.spec()), IsWeb(source) ? base::SysUTF8ToNSString(source) : nil,
                      base::SysUTF8ToNSString(document), request.resource_type, profile);
    }
  }

  ~BlockingURLLoaderFactory() override = default;

  mojo::Remote<network::mojom::URLLoaderFactory> target_;
  const content::GlobalRenderFrameHostId frame_;
  const bool navigation_;
};

}  // namespace

void SetRequestFilter(RequestFilter filter) {
  if (!filter) {
    g_filter = nil;
    return;
  }
  g_filter = ^BOOL(NSString* url, NSString* source, NSString* document, NSInteger type, NSString*) {
    return filter(url, source, document, type);
  };
}

void SetProfileRequestFilter(ProfileRequestFilter filter) {
  g_filter = [filter copy];
}

void SetUserAgentProvider(UserAgentProvider provider) {
  g_user_agent = [provider copy];
}

void ProxyURLLoaderFactory(content::RenderFrameHost* frame,
                           bool navigation,
                           network::URLLoaderFactoryBuilder& builder) {
  if ((!g_filter && !g_user_agent) || !frame) {
    return;
  }
  // A child frame's navigation is its parent's request; a page's own navigation is never blocked, but may take
  // another user agent.
  content::RenderFrameHost* requester = frame;
  if (navigation && frame->GetParentOrOuterDocument()) {
    requester = frame->GetParentOrOuterDocument();
  }
  auto [receiver, target] = builder.Append();
  base::MakeSelfDeleting<BlockingURLLoaderFactory>(std::move(receiver), std::move(target),
                                                    requester->GetGlobalId(), navigation);
}

}  // namespace openarc
