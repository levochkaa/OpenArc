// Screen and tab sharing on Windows and Linux; see embed_display_share.h.

#include "openarc/embed_display_share.h"

#include <stddef.h>

#include <map>
#include <memory>
#include <string>
#include <utility>
#include <vector>

#include "base/compiler_specific.h"
#include "base/functional/bind.h"
#include "base/memory/weak_ptr.h"
#include "base/no_destructor.h"
#include "chrome/browser/openarc_engine_hooks.h"
#include "content/public/browser/media_stream_request.h"
#include "content/public/browser/web_contents.h"
#include "openarc/display_share.h"
#include "openarc/embed_notifications.h"
#include "openarc/embed_page.h"
#include "third_party/blink/public/mojom/mediastream/media_stream.mojom.h"

namespace openarc::embed {

namespace {

// The shell's member, or null where its table (an older shell's) ends before it.
template <typename Member>
Member MoreEvent(Member oa_chrome_more_events::* member, size_t end_of_member) {
  const oa_chrome_more_events& events = MoreEvents();
  return events.size >= end_of_member ? events.*member : nullptr;
}
#define OA_SHARE_EVENT(name)                \
  MoreEvent(&oa_chrome_more_events::name, \
            offsetof(oa_chrome_more_events, name) + sizeof(oa_chrome_more_events::name))

// The shell's functions live in its library, outside Chrome, so control-flow integrity's indirect-call check would
// stop calls to them.
template <typename Function, typename... Arguments>
DISABLE_CFI_ICALL void NotifyShell(Function function, Arguments... arguments) {
  if (function) {
    function(MoreEvents().context, arguments...);
  }
}

struct PendingRequest {
  oa_chrome_page_id page;
  base::WeakPtr<content::WebContents> capturer;
  content::MediaStreamRequest request;
  content::MediaResponseCallback callback;
};

std::map<uint64_t, PendingRequest>& PendingRequests() {
  static base::NoDestructor<std::map<uint64_t, PendingRequest>> requests;
  return *requests;
}

uint64_t g_next_request = 1;

bool DisplayMediaRequest(content::WebContents* contents,
                         const content::MediaStreamRequest& request,
                         content::MediaResponseCallback& callback) {
  auto requested = OA_SHARE_EVENT(display_media_requested);
  const oa_chrome_page_id page = PageIdOf(contents);
  // A source change already has a target. Let Chrome resolve it without a second picker.
  if (!requested || !page || !request.requested_video_device_ids.empty() ||
      request.video_type != blink::mojom::MediaStreamType::DISPLAY_VIDEO_CAPTURE) {
    return false;
  }
  const uint64_t id = g_next_request++;
  PendingRequests().emplace(id, PendingRequest{page, contents->GetWeakPtr(), request, std::move(callback)});
  NotifyShell(requested, page, id, request.security_origin.spec().c_str());
  return true;
}

void ReportTabShare(content::WebContents* capturer, content::WebContents* shared) {
  const oa_chrome_page_id page = PageIdOf(capturer);
  if (page) {
    ReportCapture(capturer);
    NotifyShell(OA_SHARE_EVENT(tab_share_changed), page, PageIdOf(shared));
  }
}

}  // namespace

void InstallDisplayShare() {
  g_display_media_request = &DisplayMediaRequest;
  SetTabShareObserver(base::BindRepeating(&ReportTabShare));
}

void CancelDisplayRequests(oa_chrome_page_id page) {
  std::vector<uint64_t> ids;
  for (const auto& [id, pending] : PendingRequests()) {
    if (pending.page == page) {
      ids.push_back(id);
    }
  }
  for (auto id : ids) {
    AnswerDisplayMedia(id, nullptr, 0);
  }
}

void AnswerDisplayMedia(uint64_t request, const char* media_id, oa_chrome_page_id tab) {
  auto pending = PendingRequests().find(request);
  if (pending == PendingRequests().end()) {
    return;
  }
  PendingRequest answered = std::move(pending->second);
  PendingRequests().erase(pending);
  std::string source = tab ? TabCaptureID(ContentsOf(tab)) : std::string(media_id ? media_id : "");
  openarc::AnswerDisplayMedia(answered.capturer.get(), answered.request, source, std::move(answered.callback));
}

bool ShareTabInstead(oa_chrome_page_id capturer, oa_chrome_page_id tab) {
  return openarc::ShareTabInstead(ContentsOf(capturer), ContentsOf(tab));
}

}  // namespace openarc::embed
