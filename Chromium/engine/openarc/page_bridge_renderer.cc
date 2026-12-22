// OpenArc's scripts in the renderer of Chrome's engine. A new document's main world gets the scripts CEF's
// renderer installs there (Sources/Helper/RendererProcessApp.cc, OnContextCreated), before the page's own: the
// form observer, the FairPlay audio bridge, the protected video bridge and the protected media observer. Their
// report and send functions are closure arguments the page cannot reach; they post to the browser over the page
// bridge (page_bridge.mojom), and what the browser delivers goes to the function each script returned. Based on
// Ardia's page observer (https://github.com/ardia-browser/ardia, Apache License 2.0).

#include "openarc/page_bridge_renderer.h"

#include <optional>
#include <tuple>
#include <string>
#include <utility>
#include <vector>

#include "base/containers/span.h"
#include "base/functional/bind.h"
#include "base/json/json_writer.h"
#include "base/memory/weak_ptr.h"
#include "base/no_destructor.h"
#include "base/values.h"
#include "content/public/common/isolated_world_ids.h"
#include "content/public/renderer/render_frame.h"
#include "content/public/renderer/render_frame_observer.h"
#include "content/public/renderer/render_thread.h"
#include "content/public/renderer/render_thread_observer.h"
#include "gin/arguments.h"
#include "gin/converter.h"
#include "gin/function_template.h"
#include "mojo/public/cpp/base/big_buffer.h"
#include "mojo/public/cpp/bindings/associated_receiver_set.h"
#include "mojo/public/cpp/bindings/associated_remote.h"
#include "openarc/page_bridge.mojom.h"
#include "openarc/shared/BrowserFairPlayBridgeScript.h"
#include "openarc/shared/BrowserFormObserverScript.h"
#include "openarc/shared/BrowserPasskeyBridgeScript.h"
#include "openarc/shared/BrowserProtectedMediaObserverScript.h"
#include "openarc/shared/BrowserProtectedVideoBridgeScript.h"
#include "third_party/blink/public/common/associated_interfaces/associated_interface_provider.h"
#include "third_party/blink/public/common/associated_interfaces/associated_interface_registry.h"
#include "third_party/blink/public/platform/scheduler/web_agent_group_scheduler.h"
#include "third_party/blink/public/platform/web_string.h"
#include "third_party/blink/public/platform/web_url.h"
#include "third_party/blink/public/web/web_document.h"
#include "third_party/blink/public/web/web_local_frame.h"
#include "third_party/blink/public/web/web_script_source.h"
#include "url/gurl.h"
#include "v8/include/v8-array-buffer.h"
#include "v8/include/v8-context.h"
#include "v8/include/v8-function.h"
#include "v8/include/v8-isolate.h"
#include "v8/include/v8-local-handle.h"
#include "v8/include/v8-persistent-handle.h"
#include "v8/include/v8-primitive.h"

namespace openarc {

namespace {

constexpr char kFormsChannel[] = "forms";
constexpr char kProtectedMediaChannel[] = "protectedMedia";
constexpr char kFairPlayChannel[] = "fairPlay";
constexpr char kProtectedVideoChannel[] = "protectedVideo";
constexpr char kPasskeysChannel[] = "passkeys";

mojom::PageBridgeSettingsPtr& Settings() {
  static base::NoDestructor<mojom::PageBridgeSettingsPtr> settings(mojom::PageBridgeSettings::New());
  return *settings;
}

// The app's settings, from the browser as the process starts and when they change.
class SettingsObserver : public content::RenderThreadObserver, public mojom::PageBridgeConfig {
 public:
  void RegisterMojoInterfaces(blink::AssociatedInterfaceRegistry* registry) override {
    registry->AddInterface<mojom::PageBridgeConfig>(
        base::BindRepeating(&SettingsObserver::Bind, base::Unretained(this)));
  }
  void UnregisterMojoInterfaces(blink::AssociatedInterfaceRegistry* registry) override {
    registry->RemoveInterface(mojom::PageBridgeConfig::Name_);
  }

  void Configure(mojom::PageBridgeSettingsPtr settings) override { Settings() = std::move(settings); }

 private:
  void Bind(mojo::PendingAssociatedReceiver<mojom::PageBridgeConfig> receiver) {
    receivers_.Add(this, std::move(receiver));
  }

  mojo::AssociatedReceiverSet<mojom::PageBridgeConfig> receivers_;
};

// Pages whose media the sidebar follows, as CEF's renderer picks them; extension, DevTools and internal pages are
// left alone.
bool ObservesPage(const GURL& url) {
  return url.SchemeIsHTTPOrHTTPS() || url.SchemeIsFile() || url.SchemeIs("about") || url.SchemeIs("data") ||
         url.SchemeIs("blob");
}

bool StartsWith(const std::string& text, const std::string& prefix) {
  return text.rfind(prefix, 0) == 0;
}

// The FairPlay audio bridge's sites (Shared/BrowserProtectedMedia.cc decides the same on CEF).
bool BridgesFairPlay(const GURL& url) {
  return StartsWith(url.spec(), "https://open.spotify.com/");
}

// The protected video bridge's sites, and the origins listed for testing.
bool BridgesProtectedVideo(const GURL& url) {
  const std::string spec = url.spec();
  for (const char* origin : {"https://www.netflix.com/", "https://www.disneyplus.com/"}) {
    if (StartsWith(spec, origin)) {
      return true;
    }
  }
  for (const std::string& origin : Settings()->protected_video_test_origins) {
    if (StartsWith(spec, origin + "/")) {
      return true;
    }
  }
  return false;
}

std::string JSON(const base::DictValue& value) {
  std::string json;
  base::JSONWriter::Write(value, &json);
  return json;
}

class FrameScripts : public content::RenderFrameObserver, public mojom::PageBridge {
 public:
  explicit FrameScripts(content::RenderFrame* frame) : content::RenderFrameObserver(frame) {
    frame->GetAssociatedInterfaceRegistry()->AddInterface<mojom::PageBridge>(
        base::BindRepeating(&FrameScripts::Bind, weak_factory_.GetWeakPtr()));
  }

  // content::RenderFrameObserver:
  void OnDestruct() override { delete this; }

  // Every world gets a context; extensions' content scripts get their own, which must not replace the page's
  // scripts.
  void DidCreateScriptContext(v8::Local<v8::Context> context, int32_t world_id) override {
    if (world_id != content::ISOLATED_WORLD_ID_GLOBAL) {
      return;
    }
    Forget();
    blink::WebLocalFrame* frame = render_frame()->GetWebFrame();
    const GURL url = GURL(frame->GetDocument().Url());
    if (!ObservesPage(url)) {
      return;
    }
    v8::Isolate* isolate = frame->GetAgentGroupScheduler()->Isolate();
    v8::HandleScope handle_scope(isolate);
    v8::Context::Scope context_scope(context);
    context_.Reset(isolate, context);
    const bool main = frame->IsOutermostMainFrame();

    v8::Local<v8::Value> forms[] = {
        Function(isolate, context, &FrameScripts::ReportForm),
        Function(isolate, context, &FrameScripts::ReportSubmit),
        Function(isolate, context, &FrameScripts::ReportAddressForm),
        Function(isolate, context, &FrameScripts::ReportAddressSubmit),
        Function(isolate, context, &FrameScripts::ReportCardForm),
    };
    Install(isolate, shared::kPasswordObserverScript, "openarc://page-scripts/forms", forms, &fill_);
    // Before the media observer, which then sees the bridges' element state.
    if (main && BridgesFairPlay(url)) {
      v8::Local<v8::Value> arguments[] = {Function(isolate, context, &FrameScripts::SendFairPlay)};
      Install(isolate, shared::kFairPlayBridgeScript, "openarc://page-scripts/fair-play", arguments,
              &fair_play_receive_);
    }
    if (main && Settings()->protected_video_bridge && BridgesProtectedVideo(url)) {
      v8::Local<v8::Value> arguments[] = {Function(isolate, context, &FrameScripts::SendProtectedVideo),
                                          gin::StringToV8(isolate, Settings()->safari_user_agent)};
      Install(isolate, shared::kProtectedVideoBridgeScript, "openarc://page-scripts/protected-video", arguments,
              &protected_video_receive_);
    }
    if (url.SchemeIsHTTPOrHTTPS()) {
      v8::Local<v8::Value> arguments[] = {Function(isolate, context, &FrameScripts::ReportProtectedMedia)};
      Install(isolate, shared::kProtectedMediaObserverScript, "openarc://page-scripts/protected-media", arguments,
              nullptr);
    }
  }

  // Still before the page's scripts. Blink adds the interfaces of secure contexts, PublicKeyCredential among them,
  // only after DidCreateScriptContext.
  void DidClearWindowObject() override {
    blink::WebLocalFrame* frame = render_frame()->GetWebFrame();
    if (!Settings()->passkey_bridge || !frame->IsOutermostMainFrame() ||
        !GURL(frame->GetDocument().Url()).SchemeIsHTTPOrHTTPS()) {
      return;
    }
    v8::Isolate* isolate = frame->GetAgentGroupScheduler()->Isolate();
    v8::HandleScope handle_scope(isolate);
    // As a document commits this comes before its context, and Blink does not call again once there is one: make it
    // now, which runs DidCreateScriptContext.
    v8::Local<v8::Context> context = frame->MainWorldScriptContext();
    if (context_.IsEmpty() || !passkeys_receive_.IsEmpty()) {
      return;
    }
    v8::Context::Scope context_scope(context);
    v8::Local<v8::Value> arguments[] = {Function(isolate, context, &FrameScripts::SendPasskeys)};
    Install(isolate, shared::kPasskeyBridgeScript, "openarc://page-scripts/passkeys", arguments, &passkeys_receive_);
  }

  // The page left: its native players stop, as on CEF.
  void WillReleaseScriptContext(v8::Local<v8::Context> context, int32_t world_id) override {
    if (world_id != content::ISOLATED_WORLD_ID_GLOBAL) {
      return;
    }
    if (!protected_video_receive_.IsEmpty()) {
      Post(kProtectedVideoChannel, "{\"op\":\"reset\"}", std::nullopt);
    }
    if (!fair_play_receive_.IsEmpty()) {
      Post(kFairPlayChannel, "{\"op\":\"stop\"}", std::nullopt);
    }
    if (passkeys_asked_) {
      Post(kPasskeysChannel, "{\"op\":\"reset\"}", std::nullopt);
    }
    Forget();
  }

  // mojom::PageBridge:
  void Deliver(const std::string& channel, const std::string& json) override {
    v8::Global<v8::Function>* function = channel == kFormsChannel            ? &fill_
                                         : channel == kFairPlayChannel       ? &fair_play_receive_
                                         : channel == kProtectedVideoChannel ? &protected_video_receive_
                                         : channel == kPasskeysChannel       ? &passkeys_receive_
                                                                              : nullptr;
    if (!function || function->IsEmpty() || context_.IsEmpty()) {
      return;
    }
    blink::WebLocalFrame* frame = render_frame()->GetWebFrame();
    v8::Isolate* isolate = frame->GetAgentGroupScheduler()->Isolate();
    v8::HandleScope handle_scope(isolate);
    v8::Local<v8::Context> context = context_.Get(isolate);
    v8::Context::Scope context_scope(context);
    v8::Local<v8::Value> arguments[] = {gin::StringToV8(isolate, json)};
    std::ignore = frame->CallFunctionEvenIfScriptDisabled(function->Get(isolate), v8::Undefined(isolate), 1,
                                                          arguments);
  }

 private:
  using Method = void (FrameScripts::*)(gin::Arguments*);

  void Bind(mojo::PendingAssociatedReceiver<mojom::PageBridge> receiver) { receivers_.Add(this, std::move(receiver)); }

  void Forget() {
    fill_.Reset();
    fair_play_receive_.Reset();
    protected_video_receive_.Reset();
    passkeys_receive_.Reset();
    passkeys_asked_ = false;
    context_.Reset();
  }

  v8::Local<v8::Value> Function(v8::Isolate* isolate, v8::Local<v8::Context> context, Method method) {
    return gin::CreateFunctionTemplate(isolate, base::BindRepeating(method, weak_factory_.GetWeakPtr()))
        ->GetFunction(context)
        .ToLocalChecked();
  }

  // Runs a script that evaluates to a factory, calls it with `arguments`, and keeps the function it returns.
  template <size_t N>
  void Install(v8::Isolate* isolate,
               const char* script,
               const char* url,
               v8::Local<v8::Value> (&arguments)[N],
               v8::Global<v8::Function>* returned) {
    blink::WebLocalFrame* frame = render_frame()->GetWebFrame();
    base::WeakPtr<FrameScripts> alive = weak_factory_.GetWeakPtr();
    v8::Local<v8::Value> factory = frame->ExecuteScriptAndReturnValue(
        blink::WebScriptSource(blink::WebString::FromUtf8(script), blink::WebURL(GURL(url))));
    if (!alive || factory.IsEmpty() || !factory->IsFunction()) {
      return;
    }
    v8::Local<v8::Value> result;
    if (!frame->CallFunctionEvenIfScriptDisabled(factory.As<v8::Function>(), v8::Undefined(isolate), N, arguments)
             .ToLocal(&result) ||
        !alive) {
      return;
    }
    if (returned && result->IsFunction()) {
      returned->Reset(isolate, result.As<v8::Function>());
    }
  }

  static std::optional<std::string> NextString(gin::Arguments* args) {
    v8::Local<v8::Value> value;
    std::string text;
    if (!args->GetNext(&value) || !value->IsString() || !gin::ConvertFromV8(args->isolate(), value, &text)) {
      return std::nullopt;
    }
    return text;
  }

  void ReportForm(gin::Arguments*) {
    base::DictValue message;
    message.Set("type", "passwordForm");
    Post(kFormsChannel, JSON(message), std::nullopt);
  }

  void ReportSubmit(gin::Arguments* args) {
    std::optional<std::string> username = NextString(args);
    std::optional<std::string> password = NextString(args);
    if (!username || !password) {
      return;
    }
    base::DictValue message;
    message.Set("type", "passwordSubmit");
    message.Set("username", *username);
    message.Set("password", *password);
    Post(kFormsChannel, JSON(message), std::nullopt);
  }

  void ReportAddressForm(gin::Arguments*) {
    base::DictValue message;
    message.Set("type", "addressForm");
    Post(kFormsChannel, JSON(message), std::nullopt);
  }

  void ReportAddressSubmit(gin::Arguments* args) {
    std::optional<std::string> json = NextString(args);
    if (!json) {
      return;
    }
    base::DictValue message;
    message.Set("type", "addressSubmit");
    message.Set("json", *json);
    Post(kFormsChannel, JSON(message), std::nullopt);
  }

  void ReportCardForm(gin::Arguments*) {
    base::DictValue message;
    message.Set("type", "cardForm");
    Post(kFormsChannel, JSON(message), std::nullopt);
  }

  void ReportProtectedMedia(gin::Arguments* args) {
    std::optional<std::string> key_system = NextString(args);
    std::optional<std::string> reason = NextString(args);
    if (!key_system || !reason) {
      return;
    }
    base::DictValue message;
    message.Set("keySystem", *key_system);
    message.Set("reason", *reason);
    Post(kProtectedMediaChannel, JSON(message), std::nullopt);
  }

  void SendFairPlay(gin::Arguments* args) {
    if (std::optional<std::string> json = NextString(args)) {
      Post(kFairPlayChannel, *json, std::nullopt);
    }
  }

  void SendPasskeys(gin::Arguments* args) {
    if (std::optional<std::string> json = NextString(args)) {
      passkeys_asked_ = true;
      Post(kPasskeysChannel, *json, std::nullopt);
    }
  }

  // JSON, and for a fragment its bytes.
  void SendProtectedVideo(gin::Arguments* args) {
    std::optional<std::string> json = NextString(args);
    if (!json) {
      return;
    }
    std::optional<mojo_base::BigBuffer> data;
    v8::Local<v8::Value> value;
    if (args->GetNext(&value) && value->IsArrayBuffer()) {
      v8::Local<v8::ArrayBuffer> buffer = value.As<v8::ArrayBuffer>();
      if (buffer->ByteLength() > 0 && buffer->Data()) {
        data.emplace(base::span(static_cast<const uint8_t*>(buffer->Data()), buffer->ByteLength()));
      }
    }
    Post(kProtectedVideoChannel, *json, std::move(data));
  }

  // A prerendered page posts once it is shown, so it never binds the bridge while prerendering.
  void Post(const std::string& channel, std::string json, std::optional<mojo_base::BigBuffer> data) {
    blink::WebDocument document = render_frame()->GetWebFrame()->GetDocument();
    if (document.IsPrerendering()) {
      if (held_.empty()) {
        document.AddPostPrerenderingActivationStep(
            base::BindOnce(&FrameScripts::SendHeld, weak_factory_.GetWeakPtr()));
      }
      held_.push_back({channel, std::move(json), std::move(data)});
      return;
    }
    Send(channel, json, std::move(data));
  }

  void SendHeld() {
    std::vector<Held> held = std::move(held_);
    held_.clear();
    for (Held& message : held) {
      Send(message.channel, message.json, std::move(message.data));
    }
  }

  void Send(const std::string& channel, const std::string& json, std::optional<mojo_base::BigBuffer> data) {
    if (!host_.is_bound()) {
      render_frame()->GetRemoteAssociatedInterfaces()->GetInterface(&host_);
    }
    host_->Post(channel, json, std::move(data));
  }

  struct Held {
    std::string channel;
    std::string json;
    std::optional<mojo_base::BigBuffer> data;
  };

  mojo::AssociatedReceiverSet<mojom::PageBridge> receivers_;
  mojo::AssociatedRemote<mojom::PageBridgeHost> host_;
  v8::Global<v8::Context> context_;
  v8::Global<v8::Function> fill_;
  v8::Global<v8::Function> fair_play_receive_;
  v8::Global<v8::Function> protected_video_receive_;
  v8::Global<v8::Function> passkeys_receive_;
  bool passkeys_asked_ = false;
  std::vector<Held> held_;
  base::WeakPtrFactory<FrameScripts> weak_factory_{this};
};

}  // namespace

void StartPageBridgeRenderer() {
  static base::NoDestructor<SettingsObserver> observer;
  content::RenderThread::Get()->AddObserver(observer.get());
}

void AttachPageBridge(content::RenderFrame* frame) {
  new FrameScripts(frame);
}

}  // namespace openarc
