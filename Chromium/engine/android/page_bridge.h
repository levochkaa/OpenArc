// The browser's own scripts in a page (PageBridge.java): a channel they report on, a script for each new document and
// scripts with an answer, all in an isolated world the page cannot reach.
#ifndef OPENARC_PAGE_BRIDGE_H_
#define OPENARC_PAGE_BRIDGE_H_

#include <memory>
#include <optional>
#include <string>

#include "base/android/scoped_java_ref.h"
#include "base/functional/callback.h"
#include "base/values.h"
#include "components/js_injection/browser/js_communication_host.h"
#include "content/public/browser/global_routing_id.h"
#include "content/public/browser/render_widget_host.h"
#include "content/public/browser/web_contents_observer.h"
#include "content/public/browser/web_contents_user_data.h"
#include "services/network/public/cpp/simple_host_resolver.h"

namespace openarc {

class PageBridge : public content::WebContentsObserver,
                   public content::RenderWidgetHost::InputEventObserver,
                   public content::WebContentsUserData<PageBridge> {
 public:
  PageBridge(const PageBridge&) = delete;
  PageBridge& operator=(const PageBridge&) = delete;
  ~PageBridge() override;

  void SetClient(const base::android::JavaRef<jobject>& client);
  void OnMessage(const std::string& message);
  // The certificate of the page and its server's addresses as JSON (PageBridge.describeCertificate).
  void DescribeCertificate(base::OnceCallback<void(std::optional<std::string>)> on_result);

  // content::WebContentsObserver:
  void DidFinishNavigation(content::NavigationHandle* navigation_handle) override;
  void RenderFrameHostChanged(content::RenderFrameHost* old_host, content::RenderFrameHost* new_host) override;
  void RenderFrameDeleted(content::RenderFrameHost* host) override;

  // content::RenderWidgetHost::InputEventObserver:
  void OnInputEventAck(const content::RenderWidgetHost& host,
                       blink::mojom::InputEventResultSource source,
                       blink::mojom::InputEventResultState state,
                       const blink::WebInputEvent& event) override;

 private:
  friend class content::WebContentsUserData<PageBridge>;
  explicit PageBridge(content::WebContents* web_contents);
  // Listens to the fingers on the page of `host`, or of none.
  void Watch(content::RenderFrameHost* host);

  base::android::ScopedJavaGlobalRef<jobject> client_;
  js_injection::JsCommunicationHost scripts_;
  std::unique_ptr<network::SimpleHostResolver> resolver_;
  content::GlobalRenderFrameHostId watched_;
  bool has_told_of_pinch_ = false;

  WEB_CONTENTS_USER_DATA_KEY_DECL();
};

}  // namespace openarc

#endif  // OPENARC_PAGE_BRIDGE_H_
