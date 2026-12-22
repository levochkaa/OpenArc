// The browser's own scripts in a page (PageBridge.java): a channel they report on, a script for each new document and
// scripts with an answer, all in an isolated world the page cannot reach.
#ifndef OPENARC_PAGE_BRIDGE_H_
#define OPENARC_PAGE_BRIDGE_H_

#include <string>

#include "base/android/scoped_java_ref.h"
#include "components/js_injection/browser/js_communication_host.h"
#include "content/public/browser/web_contents_observer.h"
#include "content/public/browser/web_contents_user_data.h"

namespace openarc {

class PageBridge : public content::WebContentsObserver, public content::WebContentsUserData<PageBridge> {
 public:
  PageBridge(const PageBridge&) = delete;
  PageBridge& operator=(const PageBridge&) = delete;
  ~PageBridge() override;

  void SetClient(const base::android::JavaRef<jobject>& client);
  void OnMessage(const std::string& message);

  // content::WebContentsObserver:
  void DidFinishNavigation(content::NavigationHandle* navigation_handle) override;

 private:
  friend class content::WebContentsUserData<PageBridge>;
  explicit PageBridge(content::WebContents* web_contents);

  base::android::ScopedJavaGlobalRef<jobject> client_;
  js_injection::JsCommunicationHost scripts_;

  WEB_CONTENTS_USER_DATA_KEY_DECL();
};

}  // namespace openarc

#endif  // OPENARC_PAGE_BRIDGE_H_
