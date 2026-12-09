// Based on Cra's page protocol session (https://github.com/VictorKildahl/cra, MIT License).
#include "openarc/page_session.h"

#include <optional>
#include <string_view>

#include "base/containers/span.h"
#include "base/json/json_reader.h"
#include "base/json/json_writer.h"
#include "base/strings/sys_string_conversions.h"
#include "base/values.h"
#include "content/public/browser/devtools_agent_host.h"
#include "content/public/browser/web_contents.h"

namespace openarc {

namespace {

NSString* JSON(const base::Value& value) {
  std::string text;
  base::JSONWriter::Write(value, &text);
  return base::SysUTF8ToNSString(text);
}

bool IsFrameEmulation(const std::string& method) {
  return method == "Emulation.setEmulatedMedia" || method == "Emulation.setAutoDarkModeOverride";
}

// Frames start at once: under CEF, frames that waited for a debugger never finished loading Apple's sign-in. The
// emulation reaches a frame while it commits, before it draws.
constexpr char kAutoAttachParams[] = R"({"autoAttach":true,"waitForDebuggerOnStart":false,"flatten":true})";

}  // namespace

PageSession::PageSession(content::WebContents* contents)
    : contents_(contents), pending_([NSMutableDictionary dictionary]) {}

PageSession::~PageSession() {
  if (host_) {
    host_->DetachClient(this);
  }
  NSDictionary<NSNumber*, ProtocolReply>* pending = pending_;
  pending_ = [NSMutableDictionary dictionary];
  for (NSNumber* key in pending) {
    ProtocolReply reply = pending[key];
    dispatch_async(dispatch_get_main_queue(), ^{
      reply(nil);
    });
  }
}

void PageSession::Send(const std::string& method, const std::string& params_json, ProtocolReply reply) {
  const int id = ++next_id_;
  pending_[@(id)] = [reply copy];
  if (!host_) {
    host_ = content::DevToolsAgentHost::GetOrCreateFor(contents_);
    if (!host_ || !host_->AttachClient(this)) {
      host_ = nullptr;
      Answer(id, nil);
      return;
    }
  }
  if (IsFrameEmulation(method)) {
    frame_emulation_[method] = params_json;
    if (!auto_attaching_) {
      auto_attaching_ = true;
      Post("Target.setAutoAttach", kAutoAttachParams, std::string());
    }
    for (const std::string& session : frame_sessions_) {
      Post(method, params_json, session);
    }
  }
  // Method names are plain identifiers ("Domain.method"), so they need no escaping.
  std::string message = "{\"id\":" + std::to_string(id) + ",\"method\":\"" + method +
                        "\",\"params\":" + (params_json.empty() ? std::string("{}") : params_json) + "}";
  host_->DispatchProtocolMessage(this, base::as_byte_span(message));
}

void PageSession::Post(const std::string& method, const std::string& params_json, const std::string& session) {
  if (!host_) {
    return;
  }
  base::DictValue message;
  message.Set("id", ++next_id_);
  message.Set("method", method);
  std::optional<base::DictValue> params = base::JSONReader::ReadDict(params_json, base::JSON_PARSE_RFC);
  message.Set("params", params ? std::move(*params) : base::DictValue());
  if (!session.empty()) {
    message.Set("sessionId", session);
  }
  std::string text;
  base::JSONWriter::Write(message, &text);
  host_->DispatchProtocolMessage(this, base::as_byte_span(text));
}

void PageSession::TargetAttached(const base::DictValue& params) {
  const std::string* session = params.FindString("sessionId");
  if (!session || session->empty()) {
    return;
  }
  const std::string* type = params.FindStringByDottedPath("targetInfo.type");
  if (type && *type == "iframe") {
    frame_sessions_.insert(*session);
    for (const auto& [method, method_params] : frame_emulation_) {
      Post(method, method_params, *session);
    }
    // A frame inside this one may run in a process of its own again.
    Post("Target.setAutoAttach", kAutoAttachParams, *session);
  }
}

void PageSession::Answer(int id, NSString* result) {
  ProtocolReply reply = pending_[@(id)];
  [pending_ removeObjectForKey:@(id)];
  if (!reply) {
    return;
  }
  dispatch_async(dispatch_get_main_queue(), ^{
    reply(result);
  });
}

void PageSession::DispatchProtocolMessage(content::DevToolsAgentHost* host, base::span<const uint8_t> message) {
  std::string_view text(reinterpret_cast<const char*>(message.data()), message.size());
  std::optional<base::DictValue> dict = base::JSONReader::ReadDict(text, base::JSON_PARSE_RFC);
  if (!dict) {
    return;
  }
  std::optional<int> id = dict->FindInt("id");
  if (!id) {
    const std::string* method = dict->FindString("method");
    const base::DictValue* params = dict->FindDict("params");
    if (method && params && *method == "Target.attachedToTarget") {
      TargetAttached(*params);
    } else if (method && params && *method == "Target.detachedFromTarget") {
      if (const std::string* session = params->FindString("sessionId")) {
        frame_sessions_.erase(*session);
      }
    }
    return;
  }
  const base::Value* result = dict->Find("result");
  Answer(*id, dict->Find("error") ? nil : (result ? JSON(*result) : @"{}"));
}

void PageSession::AgentHostClosed(content::DevToolsAgentHost* host) {
  host_ = nullptr;
  auto_attaching_ = false;
  frame_sessions_.clear();
  NSDictionary<NSNumber*, ProtocolReply>* pending = [pending_ copy];
  for (NSNumber* key in pending) {
    Answer(key.intValue, nil);
  }
}

// OpenArc drives its own pages, as CEF's client did: Chrome's trusted-client checks are for remote clients.
bool PageSession::IsTrusted() {
  return true;
}

bool PageSession::MayReadLocalFiles() {
  return true;
}

bool PageSession::AllowUnsafeOperations() {
  return true;
}

}  // namespace openarc
