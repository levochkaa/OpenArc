// Screen and tab sharing on Windows and Linux; see embed_display_share.h.

#include "openarc/embed_display_share.h"

#include <stddef.h>

#include <algorithm>
#include <map>
#include <memory>
#include <set>
#include <string>
#include <utility>
#include <vector>

#include "base/barrier_closure.h"
#include "base/compiler_specific.h"
#include "base/functional/bind.h"
#include "base/json/json_writer.h"
#include "base/memory/weak_ptr.h"
#include "base/no_destructor.h"
#include "base/strings/utf_string_conversions.h"
#include "base/task/bind_post_task.h"
#include "base/values.h"
#include "chrome/browser/media/webrtc/capture_policy_utils.h"
#include "chrome/browser/media/webrtc/desktop_media_picker_factory_impl.h"
#include "chrome/browser/openarc_engine_hooks.h"
#include "content/public/browser/media_stream_request.h"
#include "content/public/browser/render_frame_host.h"
#include "content/public/browser/weak_document_ptr.h"
#include "content/public/browser/web_contents.h"
#include "openarc/display_share.h"
#include "openarc/embed_notifications.h"
#include "openarc/embed_page.h"
#include "services/network/public/mojom/permissions_policy/permissions_policy_feature.mojom.h"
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
  content::WeakDocumentPtr document;
  std::vector<std::unique_ptr<DesktopMediaList>> lists;
  std::set<std::string> offered;
  bool uses_source_list;
};

std::map<uint64_t, PendingRequest>& PendingRequests() {
  static base::NoDestructor<std::map<uint64_t, PendingRequest>> requests;
  return *requests;
}

uint64_t g_next_request = 1;

// The user can close the page or navigate away while Chromium is enumerating or while the picker is up.
bool StillAllowed(const PendingRequest& pending) {
  auto* frame = pending.document.AsRenderFrameHostIfValid();
  return pending.capturer && frame && frame->IsActive() &&
         frame->IsFeatureEnabled(network::mojom::PermissionsPolicyFeature::kDisplayCapture) &&
         capture_policy::GetAllowedCaptureLevel(pending.request.security_origin, pending.capturer.get()) ==
             AllowedScreenCaptureLevel::kUnrestricted;
}

void SourcesReady(uint64_t id) {
  auto found = PendingRequests().find(id);
  if (found == PendingRequests().end()) {
    return;
  }
  auto& pending = found->second;
  auto notify = OA_SHARE_EVENT(display_media_sources);
  if (!notify || !StillAllowed(pending)) {
    AnswerDisplayMedia(id, nullptr, 0);
    return;
  }
  base::ListValue sources;
  for (const auto& list : pending.lists) {
    for (int i = 0; i < list->GetSourceCount(); ++i) {
      const auto& source = list->GetSource(i);
      const bool screen = source.id.type == content::DesktopMediaID::TYPE_SCREEN;
      if (source.name.empty() || (screen && (pending.request.exclude_monitor_type_surfaces || source.id.id == -1)) ||
          (!screen && source.id.type != content::DesktopMediaID::TYPE_WINDOW)) {
        continue;
      }
      const std::string key = source.id.ToString();
      if (pending.offered.insert(key).second) {
        base::DictValue entry;
        entry.Set("id", key);
        entry.Set("name", base::UTF16ToUTF8(source.name));
        entry.Set("kind", screen ? "screen" : "window");
        sources.Append(std::move(entry));
      }
    }
  }
  // Update() enumerates names without thumbnails. Release the enumerators before showing the picker.
  pending.lists.clear();
  auto json = base::WriteJson(sources).value_or("[]");
  NotifyShell(notify, pending.page, id, pending.request.security_origin.spec().c_str(), json.c_str());
}

bool DisplayMediaRequest(content::WebContents* contents,
                         const content::MediaStreamRequest& request,
                         content::MediaResponseCallback& callback) {
  auto requested = OA_SHARE_EVENT(display_media_requested);
  const bool enumerate = OA_SHARE_EVENT(display_media_sources) != nullptr;
  const oa_chrome_page_id page = PageIdOf(contents);
  // Chrome handles source changes and requests that need policy-specific filtering.
  if ((!requested && !enumerate) || !page || !request.requested_video_device_ids.empty() ||
      request.video_type != blink::mojom::MediaStreamType::DISPLAY_VIDEO_CAPTURE ||
      capture_policy::GetAllowedCaptureLevel(request.security_origin, contents) !=
          AllowedScreenCaptureLevel::kUnrestricted) {
    return false;
  }
  auto* frame = content::RenderFrameHost::FromID(request.render_process_id, request.render_frame_id);
  if (!frame || !frame->IsActive() ||
      !frame->IsFeatureEnabled(network::mojom::PermissionsPolicyFeature::kDisplayCapture) ||
      (!frame->HasTransientUserActivation() && capture_policy::IsTransientActivationRequiredForGetDisplayMedia(contents))) {
    return false;
  }
  std::vector<std::unique_ptr<DesktopMediaList>> lists;
  if (enumerate) {
    using Type = DesktopMediaList::Type;
    std::vector<Type> types;
    if (!request.exclude_monitor_type_surfaces) {
      types.push_back(Type::kScreen);
    }
    types.push_back(Type::kWindow);
    lists = DesktopMediaPickerFactoryImpl::GetInstance()->CreateMediaList(types, contents, {});
    // A delegated capturer (e.g. Wayland) must present the system picker through Chromium itself.
    if (std::ranges::any_of(lists, [](const auto& list) { return list->IsSourceListDelegated(); })) {
      return false;
    }
  }
  const uint64_t id = g_next_request++;
  auto& pending = PendingRequests()
                      .emplace(id, PendingRequest{page, contents->GetWeakPtr(), request, std::move(callback),
                                                  frame->GetWeakDocumentPtr(), std::move(lists), {}, enumerate})
                      .first->second;
  if (enumerate) {
    // Keep the lists alive until their Update stacks have unwound, including synchronous and empty lists.
    auto ready = base::BarrierClosure(pending.lists.size(),
                                     base::BindPostTaskToCurrentDefault(base::BindOnce(&SourcesReady, id)));
    for (auto& list : pending.lists) {
      list->Update(ready);
    }
  } else {
    NotifyShell(requested, page, id, request.security_origin.spec().c_str());
  }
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
  if (!StillAllowed(answered) ||
      (!tab && answered.uses_source_list && !answered.offered.contains(source)) ||
      (answered.request.exclude_monitor_type_surfaces && source.starts_with("screen:"))) {
    source.clear();
  }
  // The desktop picker offers the chosen image only. It does not ask to share the computer's sound.
  if (!tab && answered.uses_source_list) {
    answered.request.audio_type = blink::mojom::MediaStreamType::NO_SERVICE;
  }
  openarc::AnswerDisplayMedia(answered.capturer.get(), answered.request, source, std::move(answered.callback));
}

bool ShareTabInstead(oa_chrome_page_id capturer, oa_chrome_page_id tab) {
  return openarc::ShareTabInstead(ContentsOf(capturer), ContentsOf(tab));
}

}  // namespace openarc::embed
