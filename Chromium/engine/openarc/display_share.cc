#include "openarc/display_share.h"

#include <map>
#include <memory>
#include <optional>
#include <set>
#include <utility>
#include <vector>

#include "base/functional/bind.h"
#include "base/memory/weak_ptr.h"
#include "base/no_destructor.h"
#include "chrome/browser/media/webrtc/desktop_capture_devices_util.h"
#include "content/public/browser/desktop_media_id.h"
#include "content/public/browser/render_frame_host.h"
#include "content/public/browser/web_contents.h"
#include "third_party/blink/public/mojom/mediastream/media_stream.mojom.h"
#include "ui/gfx/geometry/rect.h"

namespace openarc {
namespace {

TabShareChanged& Observer() {
  static base::NoDestructor<TabShareChanged> observer;
  return *observer;
}

content::WebContents* ContentsFor(const content::DesktopMediaID& id) {
  if (id.type != content::DesktopMediaID::TYPE_WEB_CONTENTS) {
    return nullptr;
  }
  content::RenderFrameHost* frame =
      content::RenderFrameHost::FromID(id.web_contents_id.render_process_id, id.web_contents_id.main_render_frame_id);
  auto* tab = frame ? content::WebContents::FromRenderFrameHost(frame) : nullptr;
  return tab && frame == tab->GetPrimaryMainFrame() ? tab : nullptr;
}

content::DesktopMediaID TabMediaID(content::WebContents* tab) {
  content::RenderFrameHost* frame = tab ? tab->GetPrimaryMainFrame() : nullptr;
  if (!frame) {
    return content::DesktopMediaID();
  }
  const auto id = frame->GetGlobalId();
  return content::DesktopMediaID(
      content::DesktopMediaID::TYPE_WEB_CONTENTS, content::DesktopMediaID::kNullId,
      content::WebContentsMediaCaptureId(id.child_id.value(), id.frame_routing_id));
}

class SwitchableShareUI;

// A page can own several independent streams. Never switch an arbitrary one.
using Streams = std::map<const content::WebContents*, std::set<SwitchableShareUI*>>;
Streams& Shares() {
  static base::NoDestructor<Streams> shares;
  return *shares;
}

// Chrome's own stream UI (the capture indicator) with the stream's way of changing its source kept, and the tab it
// shares reported as it starts, moves and stops.
class SwitchableShareUI : public content::MediaStreamUI {
 public:
  SwitchableShareUI(content::WebContents* capturer,
                    const content::DesktopMediaID& source,
                    std::unique_ptr<content::MediaStreamUI> inner)
      : capturer_(capturer->GetWeakPtr()), source_(source), inner_(std::move(inner)) {}

  ~SwitchableShareUI() override { Forget(); }

  gfx::NativeViewId OnStarted(base::RepeatingClosure stop,
                              SourceCallback source,
                              const std::string& label,
                              std::vector<content::DesktopMediaID> screen_capture_ids,
                              StateChangeCallback state_change) override {
    source_callback_ = source;
    if (capturer_) {
      entry_ = Shares().try_emplace(capturer_.get()).first;
      entry_->second.insert(this);
    }
    Report();
    return inner_ ? inner_->OnStarted(std::move(stop), std::move(source), label, std::move(screen_capture_ids),
                                      std::move(state_change))
                  : 0;
  }

  void OnDeviceStoppedForSourceChange(const std::string& label,
                                      const content::DesktopMediaID& old_media_id,
                                      const content::DesktopMediaID& new_media_id,
                                      bool captured_surface_control_active) override {
    source_ = new_media_id;
    Report();
    if (inner_) {
      inner_->OnDeviceStoppedForSourceChange(label, old_media_id, new_media_id, captured_surface_control_active);
    }
  }

  void OnDeviceStopped(const std::string& label, const content::DesktopMediaID& media_id) override {
    if (inner_) {
      inner_->OnDeviceStopped(label, media_id);
    }
    Forget();
  }

  void OnRegionCaptureRectChanged(const std::optional<gfx::Rect>& region_capture_rect) override {
    if (inner_) {
      inner_->OnRegionCaptureRectChanged(region_capture_rect);
    }
  }

  void SetFocus(const content::DesktopMediaID& media_id,
                bool focus,
                bool is_from_microtask,
                bool is_from_timer) override {
    if (inner_) {
      inner_->SetFocus(media_id, focus, is_from_microtask, is_from_timer);
    }
  }

  content::WebContents* shared() const { return ContentsFor(source_); }

  bool SwitchTo(content::WebContents* tab) {
    content::WebContents* current = shared();
    if (source_callback_.is_null() || !capturer_ || !current || !tab || tab == current || tab == capturer_.get() ||
        capturer_->GetBrowserContext() != tab->GetBrowserContext()) {
      return false;
    }
    content::DesktopMediaID id = TabMediaID(tab);
    if (id.type == content::DesktopMediaID::TYPE_NONE) {
      return false;
    }
    source_callback_.Run(id, /*captured_surface_control_active=*/false);
    return true;
  }

 private:
  void Report() {
    if (Observer() && capturer_) {
      auto entry = Shares().find(capturer_.get());
      content::WebContents* tab = nullptr;
      if (entry != Shares().end() && entry->second.size() == 1) {
        auto* stream = *entry->second.begin();
        if (!stream->source_callback_.is_null()) {
          tab = stream->shared();
        }
      }
      Observer().Run(capturer_.get(), tab);
    }
  }

  void Forget() {
    if (entry_ == Shares().end()) {
      return;
    }
    entry_->second.erase(this);
    if (entry_->second.empty()) {
      Shares().erase(entry_);
    }
    entry_ = Shares().end();
    Report();
  }

  base::WeakPtr<content::WebContents> capturer_;
  // The stream can outlive its capturer. Keep its map entry until the last stream leaves.
  Streams::iterator entry_ = Shares().end();
  content::DesktopMediaID source_;
  std::unique_ptr<content::MediaStreamUI> inner_;
  SourceCallback source_callback_;
};

void Refuse(content::MediaResponseCallback callback) {
  blink::mojom::StreamDevicesSet empty;
  std::move(callback).Run(empty, blink::mojom::MediaStreamRequestResult::PERMISSION_DENIED_BY_USER, nullptr);
}

}  // namespace

void SetTabShareObserver(TabShareChanged observer) {
  Observer() = std::move(observer);
}

void AnswerDisplayMedia(content::WebContents* capturer,
                        const content::MediaStreamRequest& request,
                        const std::string& media_id,
                        content::MediaResponseCallback callback) {
  content::DesktopMediaID source = media_id.empty() ? content::DesktopMediaID() : content::DesktopMediaID::Parse(media_id);
  if (!capturer || source.type == content::DesktopMediaID::TYPE_NONE) {
    Refuse(std::move(callback));
    return;
  }
  if (source.type == content::DesktopMediaID::TYPE_WEB_CONTENTS) {
    auto* tab = ContentsFor(source);
    if (!tab || tab == capturer || tab->GetBrowserContext() != capturer->GetBrowserContext()) {
      Refuse(std::move(callback));
      return;
    }
  }
  base::WeakPtr<content::WebContents> weak_capturer = capturer->GetWeakPtr();
  // Chrome's own devices for the picked source: its display_media_info, which content requires, its audio and the
  // capture indicator. OpenArc shows no sharing bar of Chrome's.
  GetDevicesForDesktopCapture(
      capturer, source, request.video_type, request.audio_type, request.security_origin,
      /*capture_audio=*/request.audio_type == blink::mojom::MediaStreamType::DISPLAY_AUDIO_CAPTURE,
      /*disable_local_echo=*/false, /*suppress_local_audio_playback=*/false, /*restrict_own_audio=*/false,
      /*display_notification=*/false, /*application_title=*/std::u16string(),
      /*captured_surface_control_active=*/false,
      base::BindOnce(
          [](base::WeakPtr<content::WebContents> capturer, content::DesktopMediaID source,
             content::MediaResponseCallback callback, blink::mojom::StreamDevices devices,
             std::unique_ptr<content::MediaStreamUI> ui) {
            if (!capturer) {
              Refuse(std::move(callback));
              return;
            }
            blink::mojom::StreamDevicesSet devices_set;
            devices_set.stream_devices.emplace_back(
                blink::mojom::StreamDevices::New(devices.audio_device, devices.video_device));
            std::move(callback).Run(devices_set, blink::mojom::MediaStreamRequestResult::OK,
                                    std::make_unique<SwitchableShareUI>(capturer.get(), source, std::move(ui)));
          },
          weak_capturer, source, std::move(callback)));
}

std::string TabCaptureID(content::WebContents* tab) {
  content::DesktopMediaID id = TabMediaID(tab);
  return id.type == content::DesktopMediaID::TYPE_NONE ? std::string() : id.ToString();
}

bool IsSharingDisplay(content::WebContents* capturer) {
  return Shares().contains(capturer);
}

bool ShareTabInstead(content::WebContents* capturer, content::WebContents* tab) {
  auto entry = Shares().find(capturer);
  return entry != Shares().end() && entry->second.size() == 1 && (*entry->second.begin())->SwitchTo(tab);
}

}  // namespace openarc
