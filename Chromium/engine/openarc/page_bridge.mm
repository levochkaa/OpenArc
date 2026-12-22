// The browser's side of the page bridge. A frame's scripts post through PageBridgeHost, which hands the message to
// the page's delegate (chrome_page.mm, PageBridgeMessage); the app's answers go back through the frame's
// PageBridge. Every renderer gets the app's settings as its process starts, before it commits a page.

#import "openarc/page_bridge.h"

#include <optional>
#include <utility>
#include <vector>

#include "base/no_destructor.h"
#include "base/strings/sys_string_conversions.h"
#include "content/public/browser/render_frame_host.h"
#include "content/public/browser/render_frame_host_receiver_set.h"
#include "content/public/browser/render_process_host.h"
#include "content/public/browser/render_process_host_creation_observer.h"
#include "content/public/browser/web_contents.h"
#include "content/public/browser/web_contents_user_data.h"
#include "ipc/ipc_channel_proxy.h"
#include "mojo/public/cpp/base/big_buffer.h"
#include "mojo/public/cpp/bindings/associated_remote.h"
#include "openarc/chrome_page.h"
#include "openarc/page_bridge.mojom.h"
#include "third_party/blink/public/common/associated_interfaces/associated_interface_provider.h"
#include "third_party/blink/public/common/associated_interfaces/associated_interface_registry.h"

namespace openarc {

namespace {

// Set once Chrome's browser process runs; the app sends its settings before ChromeMain too.
bool g_started = false;

mojom::PageBridgeSettingsPtr& Settings() {
  static base::NoDestructor<mojom::PageBridgeSettingsPtr> settings(mojom::PageBridgeSettings::New());
  return *settings;
}

void SendSettings(content::RenderProcessHost* host) {
  IPC::ChannelProxy* channel = host->GetChannel();
  if (!channel) {
    return;
  }
  mojo::AssociatedRemote<mojom::PageBridgeConfig> config;
  channel->GetRemoteAssociatedInterface(&config);
  config->Configure(Settings().Clone());
}

// Every running renderer gets the settings when they change.
void UseSettings(mojom::PageBridgeSettingsPtr settings) {
  if (Settings()->Equals(*settings)) {
    return;
  }
  Settings() = std::move(settings);
  if (!g_started) {
    return;
  }
  for (auto it = content::RenderProcessHost::AllHostsIterator(); !it.IsAtEnd(); it.Advance()) {
    content::RenderProcessHost* host = it.GetCurrentValue();
    if (host->IsInitializedAndNotDead()) {
      SendSettings(host);
    }
  }
}

class SettingsSender : public content::RenderProcessHostCreationObserver {
 public:
  void OnRenderProcessHostCreated(content::RenderProcessHost* host) override { SendSettings(host); }
};

// The frames of one page that post, each to the page's delegate.
class PageBridgeHosts : public content::WebContentsUserData<PageBridgeHosts>, public mojom::PageBridgeHost {
 public:
  static void Bind(content::RenderFrameHost* frame, mojo::PendingAssociatedReceiver<mojom::PageBridgeHost> receiver) {
    content::WebContents* contents = content::WebContents::FromRenderFrameHost(frame);
    if (!contents) {
      return;
    }
    CreateForWebContents(contents);
    FromWebContents(contents)->receivers_.Bind(frame, std::move(receiver));
  }

  // mojom::PageBridgeHost:
  void Post(const std::string& channel, const std::string& json, std::optional<mojo_base::BigBuffer> data) override {
    NSData* bytes = data && data->size() ? [NSData dataWithBytes:data->data() length:data->size()] : nil;
    PageBridgeMessage(&receivers_.CurrentTargetFrame(), channel, json, bytes);
  }

 private:
  friend class content::WebContentsUserData<PageBridgeHosts>;

  explicit PageBridgeHosts(content::WebContents* contents)
      : content::WebContentsUserData<PageBridgeHosts>(*contents), receivers_(contents, this) {}

  content::RenderFrameHostReceiverSet<mojom::PageBridgeHost> receivers_;

  WEB_CONTENTS_USER_DATA_KEY_DECL();
};

WEB_CONTENTS_USER_DATA_KEY_IMPL(PageBridgeHosts);

}  // namespace

void ExposePageBridge(content::RenderFrameHost& frame, blink::AssociatedInterfaceRegistry& registry) {
  registry.AddInterface<mojom::PageBridgeHost>(base::BindRepeating(&PageBridgeHosts::Bind, &frame));
}

void StartPageBridge() {
  static base::NoDestructor<SettingsSender> sender;
  g_started = true;
}

void SetPageBridgeSettings(BOOL protectedVideoBridge, NSArray<NSString*>* testOrigins, NSString* safariUserAgent) {
  mojom::PageBridgeSettingsPtr settings = mojom::PageBridgeSettings::New();
  settings->protected_video_bridge = protectedVideoBridge;
  for (NSString* origin in testOrigins) {
    settings->protected_video_test_origins.push_back(base::SysNSStringToUTF8(origin));
  }
  settings->safari_user_agent = base::SysNSStringToUTF8(safariUserAgent ?: @"");
  settings->passkey_bridge = Settings()->passkey_bridge;
  UseSettings(std::move(settings));
}

void SetPasskeyBridge(BOOL on) {
  mojom::PageBridgeSettingsPtr settings = Settings().Clone();
  settings->passkey_bridge = on;
  UseSettings(std::move(settings));
}

void DeliverToFrame(content::RenderFrameHost* frame, const std::string& channel, const std::string& json) {
  if (!frame || !frame->IsRenderFrameLive()) {
    return;
  }
  mojo::AssociatedRemote<mojom::PageBridge> bridge;
  frame->GetRemoteAssociatedInterfaces()->GetInterface(&bridge);
  bridge->Deliver(channel, json);
}

}  // namespace openarc
