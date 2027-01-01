#include "openarc/page_bridge.h"

#include <memory>
#include <optional>
#include <utility>
#include <variant>
#include <vector>

#include "base/android/callback_android.h"
#include "base/android/jni_string.h"
#include "base/functional/bind.h"
#include "base/json/json_writer.h"
#include "base/memory/weak_ptr.h"
#include "base/strings/utf_string_conversions.h"
#include "base/values.h"
#include "chrome/browser/performance_manager/policies/page_discarding_helper.h"
#include "chrome/common/chrome_isolated_world_ids.h"
#include "components/download/public/common/download_url_parameters.h"
#include "components/embedder_support/user_agent_utils.h"
#include "components/js_injection/browser/web_message.h"
#include "components/js_injection/browser/web_message_host.h"
#include "components/js_injection/browser/web_message_host_factory.h"
#include "components/performance_manager/public/graph/page_node.h"
#include "components/performance_manager/public/performance_manager.h"
#include "components/security_interstitials/content/security_interstitial_tab_helper.h"
#include "content/public/browser/browser_context.h"
#include "content/public/browser/download_manager.h"
#include "content/public/browser/download_request_utils.h"
#include "content/public/browser/navigation_controller.h"
#include "content/public/browser/navigation_entry.h"
#include "content/public/browser/navigation_handle.h"
#include "content/public/browser/page.h"
#include "content/public/browser/render_frame_host.h"
#include "content/public/browser/render_process_host.h"
#include "content/public/browser/ssl_status.h"
#include "content/public/browser/storage_partition.h"
#include "content/public/browser/weak_document_ptr.h"
#include "content/public/browser/web_contents.h"
#include "content/public/common/referrer.h"
#include "net/base/address_list.h"
#include "net/base/net_errors.h"
#include "net/base/network_anonymization_key.h"
#include "net/base/schemeful_site.h"
#include "net/cert/x509_certificate.h"
#include "net/dns/public/host_resolver_results.h"
#include "net/dns/public/resolve_error_info.h"
#include "net/traffic_annotation/network_traffic_annotation.h"
#include "services/network/public/mojom/host_resolver.mojom.h"
#include "services/network/public/mojom/network_context.mojom.h"
#include "services/network/public/mojom/referrer_policy.mojom.h"
#include "third_party/blink/public/mojom/frame/user_activation_notification_type.mojom.h"
#include "ui/events/mobile_scroller.h"
#include "url/gurl.h"
#include "url/scheme_host_port.h"

// Must come after all headers that specialize FromJniType() / ToJniType().
#include "openarc/jni_headers/PageBridge_jni.h"

namespace openarc {

namespace {

// PageBridge.CHANNEL.
constexpr char16_t kChannel[] = u"openArcPageTools";
constexpr int32_t kWorld = ISOLATED_WORLD_ID_CHROME_INTERNAL;

constexpr net::NetworkTrafficAnnotationTag kTrafficAnnotation =
    net::DefineNetworkTrafficAnnotation("openarc_download", R"(
        semantics {
          sender: "Downloads"
          description: "Downloads a link or a file the person chose in the browser."
          trigger: "The person downloads a link, an image or a finished download again."
          data: "The address and the cookies of its site."
          destination: WEBSITE
        }
        policy {
          cookies_allowed: YES
          cookies_store: "user"
          setting: "Only a person's own action starts it."
          policy_exception_justification: "Not implemented."
        })");

class MessageHost : public js_injection::WebMessageHost {
 public:
  explicit MessageHost(base::WeakPtr<content::WebContents> web_contents) : web_contents_(std::move(web_contents)) {}

  void OnPostMessage(std::unique_ptr<js_injection::WebMessage> message) override {
    const auto* text = std::get_if<std::u16string>(&message->message);
    PageBridge* bridge = web_contents_ ? PageBridge::FromWebContents(web_contents_.get()) : nullptr;
    if (text && bridge) {
      bridge->OnMessage(base::UTF16ToUTF8(*text));
    }
  }

 private:
  base::WeakPtr<content::WebContents> web_contents_;
};

// Only the page's own document has a channel; a frame's messages go nowhere.
class SilentHost : public js_injection::WebMessageHost {
  void OnPostMessage(std::unique_ptr<js_injection::WebMessage> message) override {}
};

class HostFactory : public js_injection::WebMessageHostFactory {
 public:
  explicit HostFactory(content::WebContents* web_contents) : web_contents_(web_contents->GetWeakPtr()) {}

  base::WeakPtr<js_injection::WebMessageHostFactory> GetWeakPtr() override { return weak_factory_.GetWeakPtr(); }

  std::unique_ptr<js_injection::WebMessageHost> CreateHost(const std::string& top_level_origin,
                                                           const std::string& origin,
                                                           bool is_main_frame,
                                                           js_injection::WebMessageReplyProxy* proxy) override {
    if (!is_main_frame) {
      return std::make_unique<SilentHost>();
    }
    return std::make_unique<MessageHost>(web_contents_);
  }

 private:
  base::WeakPtr<content::WebContents> web_contents_;
  base::WeakPtrFactory<js_injection::WebMessageHostFactory> weak_factory_{this};
};

}  // namespace

PageBridge::PageBridge(content::WebContents* web_contents)
    : content::WebContentsObserver(web_contents),
      content::WebContentsUserData<PageBridge>(*web_contents),
      scripts_(web_contents) {
  scripts_.AddWebMessageHostFactory(std::make_unique<HostFactory>(web_contents), kChannel, {"*"}, kWorld);
  Watch(web_contents->GetPrimaryMainFrame());
}

PageBridge::~PageBridge() {
  Watch(nullptr);
}

void PageBridge::SetClient(const base::android::JavaRef<jobject>& client) {
  client_.Reset(client);
}

void PageBridge::OnMessage(const std::string& message) {
  Java_PageBridge_onMessage(base::android::AttachCurrentThread(), client_, message);
}

void PageBridge::DescribeCertificate(base::OnceCallback<void(std::optional<std::string>)> on_result) {
  content::NavigationEntry* entry = web_contents()->GetController().GetLastCommittedEntry();
  const scoped_refptr<net::X509Certificate> certificate = entry ? entry->GetSSL().certificate : nullptr;
  if (!certificate) {
    std::move(on_result).Run(std::nullopt);
    return;
  }
  std::vector<std::string> names;
  certificate->GetSubjectAltName(&names, nullptr);
  if (names.empty()) {
    names.push_back(certificate->subject().GetDisplayName());
  }
  base::ListValue name_list;
  for (std::string& name : names) {
    name_list.Append(std::move(name));
  }
  const net::CertPrincipal& issuer = certificate->issuer();
  std::string issuer_name = issuer.GetDisplayName();
  if (!issuer.organization_names.empty() && issuer.organization_names.front() != issuer_name) {
    issuer_name += ", " + issuer.organization_names.front();
  }
  base::DictValue description;
  description.Set("names", std::move(name_list));
  description.Set("issuer", std::move(issuer_name));

  // The failed connection leaves no address behind, but the answer it used is in the resolver's cache. Only the cache
  // is asked, so that a site behind a proxy is not looked up past it.
  const GURL& url = entry->GetURL();
  auto parameters = network::mojom::ResolveHostParameters::New();
  parameters->source = net::HostResolverSource::LOCAL_ONLY;
  parameters->cache_usage = network::mojom::ResolveHostParameters::CacheUsage::STALE_ALLOWED;
  resolver_ = network::SimpleHostResolver::Create(
      web_contents()->GetPrimaryMainFrame()->GetStoragePartition()->GetNetworkContext());
  resolver_->ResolveHost(
      network::mojom::HostResolverHost::NewSchemeHostPort(url::SchemeHostPort(url)),
      net::NetworkAnonymizationKey::CreateSameSite(net::SchemefulSite(url)), std::move(parameters),
      base::BindOnce(
          [](base::DictValue description, base::OnceCallback<void(std::optional<std::string>)> on_result, int result,
             const net::ResolveErrorInfo&, const net::AddressList& addresses, const net::HostResolverEndpointResults&) {
            base::ListValue list;
            if (result == net::OK) {
              for (const net::IPEndPoint& endpoint : addresses) {
                list.Append(endpoint.ToStringWithoutPort());
              }
            }
            description.Set("addresses", std::move(list));
            std::move(on_result).Run(base::WriteJson(description));
          },
          std::move(description), std::move(on_result)));
}

void PageBridge::DidFinishNavigation(content::NavigationHandle* navigation_handle) {
  if (!navigation_handle->HasCommitted() || navigation_handle->IsSameDocument() || !client_) {
    return;
  }
  content::RenderFrameHost* frame = navigation_handle->GetRenderFrameHost();
  if (!frame || !frame->GetPage().IsPrimary()) {
    return;
  }
  const std::string page_url = frame->GetPage().GetMainDocument().GetLastCommittedURL().spec();
  const std::u16string script =
      Java_PageBridge_onDocument(base::android::AttachCurrentThread(), client_, frame->GetLastCommittedURL().spec(),
                                 page_url, navigation_handle->IsInPrimaryMainFrame());
  if (!script.empty() && !navigation_handle->IsErrorPage()) {
    frame->ExecuteJavaScriptInIsolatedWorld(script, base::NullCallback(), kWorld);
  }
}

void PageBridge::Watch(content::RenderFrameHost* host) {
  if (content::RenderFrameHost* last = content::RenderFrameHost::FromID(watched_)) {
    last->GetRenderWidgetHost()->RemoveInputEventObserver(this);
  }
  watched_ = host ? host->GetGlobalId() : content::GlobalRenderFrameHostId();
  if (host) {
    host->GetRenderWidgetHost()->AddInputEventObserver(this);
  }
}

void PageBridge::RenderFrameHostChanged(content::RenderFrameHost* old_host, content::RenderFrameHost* new_host) {
  if (new_host->IsInPrimaryMainFrame()) {
    Watch(new_host);
  }
}

void PageBridge::RenderFrameDeleted(content::RenderFrameHost* host) {
  if (host->GetGlobalId() == watched_) {
    Watch(nullptr);
  }
}

void PageBridge::OnInputEventAck(const content::RenderWidgetHost& host,
                                 blink::mojom::InputEventResultSource source,
                                 blink::mojom::InputEventResultState state,
                                 const blink::WebInputEvent& event) {
  if (event.GetType() == blink::WebInputEvent::Type::kGesturePinchBegin) {
    has_told_of_pinch_ = false;
    return;
  }
  // The beginning comes either way. A move does not when the page's script took the touch, and it counts as consumed
  // where `touch-action` forbids it.
  if (event.GetType() != blink::WebInputEvent::Type::kGesturePinchUpdate || has_told_of_pinch_ || !client_ ||
      state == blink::mojom::InputEventResultState::kConsumed) {
    return;
  }
  has_told_of_pinch_ = true;
  Java_PageBridge_onPinch(base::android::AttachCurrentThread(), client_);
}

WEB_CONTENTS_USER_DATA_KEY_IMPL(PageBridge);

static void JNI_PageBridge_Connect(JNIEnv* env,
                                   const base::android::JavaRef<jobject>& client,
                                   content::WebContents* web_contents) {
  if (web_contents) {
    PageBridge::GetOrCreateForWebContents(web_contents)->SetClient(client);
  }
}

static void JNI_PageBridge_Evaluate(JNIEnv* env,
                                    content::WebContents* web_contents,
                                    const std::u16string& script,
                                    const base::android::JavaRef<jobject>& on_result) {
  base::android::ScopedJavaGlobalRef<jobject> callback(on_result);
  if (!web_contents || !web_contents->GetPrimaryMainFrame()->IsRenderFrameLive()) {
    base::android::RunOptionalStringCallbackAndroid(callback, std::nullopt);
    return;
  }
  web_contents->GetPrimaryMainFrame()->ExecuteJavaScriptInIsolatedWorld(
      script,
      base::BindOnce(
          [](const base::android::ScopedJavaGlobalRef<jobject>& callback, base::Value value) {
            base::android::RunOptionalStringCallbackAndroid(callback, base::WriteJson(value));
          },
          std::move(callback)),
      kWorld);
}

static void JNI_PageBridge_ShowVideoAlone(JNIEnv* env, content::WebContents* web_contents, bool is_alone) {
  if (!web_contents) {
    return;
  }
  // The video of a player that plays may be in any frame. The script leaves alone what a page has in fullscreen itself.
  static constexpr char16_t kFind[] = uR"((() => {
    if (document.fullscreenElement) return false;
    let best = null, size = 0;
    const look = root => {
      for (const element of root.querySelectorAll('*')) {
        if (element.shadowRoot) look(element.shadowRoot);
        if (!(element instanceof HTMLVideoElement) || element.paused || element.ended || !element.videoWidth) continue;
        const box = element.getBoundingClientRect(), area = box.width * box.height * (element.muted ? 0.01 : 1);
        if (area > size) { best = element; size = area; }
      }
    };
    look(document);
    globalThis.openArcAlone = best;
    return !!best;
  })())";
  static constexpr char16_t kEnter[] = uR"((() => {
    globalThis.openArcAlone?.requestFullscreen({navigationUI: 'hide'}).catch(() => { globalThis.openArcAlone = null; });
  })())";
  static constexpr char16_t kLeave[] = uR"((() => {
    const alone = globalThis.openArcAlone;
    globalThis.openArcAlone = null;
    if (alone && document.fullscreenElement) document.exitFullscreen().catch(() => {});
  })())";
  web_contents->GetPrimaryMainFrame()->ForEachRenderFrameHost([is_alone](content::RenderFrameHost* frame) {
    if (!frame->IsRenderFrameLive() || !frame->IsActive()) {
      return;
    }
    if (!is_alone) {
      frame->ExecuteJavaScriptInIsolatedWorld(kLeave, base::NullCallback(), kWorld);
      return;
    }
    frame->ExecuteJavaScriptInIsolatedWorld(
        kFind,
        base::BindOnce(
            [](content::WeakDocumentPtr document, base::Value found) {
              content::RenderFrameHost* frame = document.AsRenderFrameHostIfValid();
              if (!frame || !found.is_bool() || !found.GetBool()) {
                return;
              }
              // Fullscreen needs a person's action, and leaving the app is one: for the frame with the video alone.
              frame->NotifyUserActivation(blink::mojom::UserActivationNotificationType::kInteraction);
              frame->ExecuteJavaScriptInIsolatedWorld(kEnter, base::NullCallback(), kWorld);
            },
            frame->GetWeakDocumentPtr()),
        kWorld);
  });
}

static bool JNI_PageBridge_ShowsWarning(JNIEnv* env, content::WebContents* web_contents) {
  auto* helper = web_contents
                     ? security_interstitials::SecurityInterstitialTabHelper::FromWebContents(web_contents)
                     : nullptr;
  return helper && helper->IsDisplayingInterstitial();
}

static void JNI_PageBridge_SetDeviceHidden(JNIEnv* env, bool is_hidden) {
  embedder_support::SetDeviceHidden(is_hidden);
  content::RenderProcessHost::UpdateUserAgentMetadata();
}

static void JNI_PageBridge_SetSmoothScrolling(JNIEnv* env, bool is_on) {
  ui::MobileScroller::SetSlower(is_on);
}

static void JNI_PageBridge_DescribeCertificate(JNIEnv* env,
                                               content::WebContents* web_contents,
                                               const base::android::JavaRef<jobject>& on_result) {
  base::android::ScopedJavaGlobalRef<jobject> callback(on_result);
  if (!web_contents) {
    base::android::RunOptionalStringCallbackAndroid(callback, std::nullopt);
    return;
  }
  PageBridge::GetOrCreateForWebContents(web_contents)
      ->DescribeCertificate(base::BindOnce(
          [](const base::android::ScopedJavaGlobalRef<jobject>& callback, std::optional<std::string> description) {
            base::android::RunOptionalStringCallbackAndroid(callback, std::move(description));
          },
          std::move(callback)));
}

static bool JNI_PageBridge_Sleep(JNIEnv* env, content::WebContents* web_contents) {
  using performance_manager::PerformanceManager;
  if (!web_contents || web_contents->WasDiscarded() || !PerformanceManager::IsAvailable()) {
    return false;
  }
  auto* helper =
      performance_manager::policies::PageDiscardingHelper::GetFromGraph(PerformanceManager::GetGraph());
  const base::WeakPtr<performance_manager::PageNode> page =
      PerformanceManager::GetPrimaryPageNodeForWebContents(web_contents);
  // It leaves alone a page that would lose something: sound, a call, a form a person has filled in.
  return helper && page &&
         helper->ImmediatelyDiscardMultiplePages({page.get()}, mojom::LifecycleUnitDiscardReason::PROACTIVE);
}

static void JNI_PageBridge_CopyImage(JNIEnv* env, content::WebContents* web_contents, jint x, jint y) {
  if (!web_contents) {
    return;
  }
  // The long press gave its frame the focus.
  content::RenderFrameHost* frame = web_contents->GetFocusedFrame();
  (frame ? frame : web_contents->GetPrimaryMainFrame())->CopyImageAt(x, y);
}

static void JNI_PageBridge_Download(JNIEnv* env,
                                    content::WebContents* web_contents,
                                    const std::string& url,
                                    const std::string& referrer,
                                    const std::u16string& name) {
  const GURL address(url);
  if (!web_contents || !address.is_valid()) {
    return;
  }
  std::unique_ptr<download::DownloadUrlParameters> parameters =
      content::DownloadRequestUtils::CreateDownloadForWebContentsMainFrame(web_contents, address, kTrafficAnnotation);
  content::Referrer page{GURL(referrer), network::mojom::ReferrerPolicy::kStrictOriginWhenCrossOrigin};
  if (page.url.is_valid()) {
    // The network service refuses a request whose referrer says more than its policy allows. A file the page made goes
    // over no network, and the browser reads its page from here.
    if (address.SchemeIsHTTPOrHTTPS()) {
      page = content::Referrer::SanitizeForRequest(address, page);
    }
    parameters->set_referrer(page.url);
    parameters->set_referrer_policy(content::Referrer::ReferrerPolicyForUrlRequest(page.policy));
  }
  parameters->set_suggested_name(name);
  parameters->set_prefer_cache(true);
  web_contents->GetBrowserContext()->GetDownloadManager()->DownloadUrl(std::move(parameters));
}

}  // namespace openarc

DEFINE_JNI(PageBridge)
