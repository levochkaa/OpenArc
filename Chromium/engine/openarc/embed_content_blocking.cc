// OpenArc's built-in blocker on Windows and Linux; see embed_content_blocking.h. The same decision as
// content_blocking.mm on macOS: the page's site decides whether the lists apply, and the frame that made the request
// is the site it comes from.

#include "openarc/embed_content_blocking.h"

#include <string>
#include <utility>

#include "base/compiler_specific.h"
#include "base/functional/bind.h"
#include "base/memory/self_deleting.h"
#include "content/public/browser/browser_context.h"
#include "content/public/browser/global_routing_id.h"
#include "content/public/browser/render_frame_host.h"
#include "mojo/public/cpp/bindings/pending_receiver.h"
#include "mojo/public/cpp/bindings/pending_remote.h"
#include "mojo/public/cpp/bindings/remote.h"
#include "net/base/net_errors.h"
#include "services/network/public/cpp/resource_request.h"
#include "services/network/public/cpp/self_deleting_url_loader_factory.h"
#include "services/network/public/cpp/url_loader_completion_status.h"
#include "services/network/public/cpp/url_loader_factory_builder.h"
#include "services/network/public/mojom/url_loader.mojom.h"
#include "url/gurl.h"
#include "url/origin.h"

namespace openarc::embed {

namespace {

RequestFilter g_filter = nullptr;
ProfileRequestFilter g_profile_filter = nullptr;
void* g_filter_context = nullptr;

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

// The filter lives in the shell's library, outside Chrome, so control-flow integrity's indirect-call check would
// stop the call.
DISABLE_CFI_ICALL bool RunFilter(const std::string& url,
                                 const std::string* source,
                                 const std::string& document,
                                 int64_t type,
                                 content::BrowserContext* browser) {
  if (g_profile_filter) {
    const std::string profile = browser->IsOffTheRecord() ? std::string() : browser->GetPath().BaseName().AsUTF8Unsafe();
    return g_profile_filter(g_filter_context, url.c_str(), source ? source->c_str() : nullptr, document.c_str(), type,
                            profile.empty() ? nullptr : profile.c_str());
  }
  return g_filter(g_filter_context, url.c_str(), source ? source->c_str() : nullptr, document.c_str(), type);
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
    target_->CreateLoaderAndStart(std::move(loader), request_id, options, request, std::move(client),
                                  traffic_annotation);
  }

 private:
  // The engine updates a frame's URL after its page commits, while the new page's first requests may already be
  // here, so the request's initiator, which the page itself names, wins over a frame URL of another origin.
  bool ShouldBlock(const network::ResourceRequest& request) {
    if (!g_filter && !g_profile_filter) {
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
    return RunFilter(request.url.spec(), IsWeb(source) ? &source : nullptr, document, request.resource_type,
                     frame->GetBrowserContext());
  }

  ~BlockingURLLoaderFactory() override = default;

  mojo::Remote<network::mojom::URLLoaderFactory> target_;
  const content::GlobalRenderFrameHostId frame_;
  const bool navigation_;
};

}  // namespace

void SetRequestFilter(RequestFilter filter, void* context) {
  g_profile_filter = nullptr;
  g_filter = filter;
  g_filter_context = context;
}

void SetProfileRequestFilter(ProfileRequestFilter filter, void* context) {
  g_filter = nullptr;
  g_profile_filter = filter;
  g_filter_context = context;
}

void ProxyURLLoaderFactory(content::RenderFrameHost* frame,
                           bool navigation,
                           network::URLLoaderFactoryBuilder& builder) {
  if ((!g_filter && !g_profile_filter) || !frame) {
    return;
  }
  // A child frame's navigation is its parent's request; a page's own navigation is never blocked.
  content::RenderFrameHost* requester = frame;
  if (navigation) {
    requester = frame->GetParentOrOuterDocument();
    if (!requester) {
      return;
    }
  }
  auto [receiver, target] = builder.Append();
  base::MakeSelfDeleting<BlockingURLLoaderFactory>(std::move(receiver), std::move(target),
                                                    requester->GetGlobalId(), navigation);
}

}  // namespace openarc::embed
