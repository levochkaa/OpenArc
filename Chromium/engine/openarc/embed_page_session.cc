// Based on Cra's page protocol session (https://github.com/VictorKildahl/cra, MIT License).
#include "openarc/embed_page_session.h"

#include <map>
#include <memory>
#include <optional>
#include <string>
#include <string_view>
#include <utility>

#include "base/compiler_specific.h"
#include "base/containers/span.h"
#include "base/functional/bind.h"
#include "base/json/json_reader.h"
#include "base/json/json_writer.h"
#include "base/memory/weak_ptr.h"
#include "base/memory/scoped_refptr.h"
#include "base/no_destructor.h"
#include "base/task/single_thread_task_runner.h"
#include "base/values.h"
#include "content/public/browser/devtools_agent_host.h"
#include "content/public/browser/devtools_agent_host_client.h"
#include "content/public/browser/web_contents.h"

namespace openarc::embed {

namespace {

using Done = void (*)(void* context, const char* result_json);

// Calls into the shell's library are exempt from control-flow integrity's indirect-call check.
DISABLE_CFI_ICALL void RunDone(Done done, void* context, std::optional<std::string> result) {
  done(context, result ? result->c_str() : nullptr);
}

void AnswerLater(Done done, void* context, std::optional<std::string> result) {
  if (!done) {
    return;
  }
  base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
      FROM_HERE, base::BindOnce(&RunDone, done, context, std::move(result)));
}

class Session : public content::DevToolsAgentHostClient {
 public:
  explicit Session(content::WebContents* contents) : contents_(contents->GetWeakPtr()) {}

  content::WebContents* contents() const { return contents_.get(); }
  Session(const Session&) = delete;
  Session& operator=(const Session&) = delete;

  ~Session() override {
    if (host_) {
      host_->DetachClient(this);
    }
    AnswerAll();
  }

  void Send(const std::string& method, const std::string& params_json, Done done, void* context) {
    const int id = ++next_id_;
    pending_[id] = {done, context};
    if (!host_ && contents_) {
      host_ = content::DevToolsAgentHost::GetOrCreateFor(contents_.get());
      if (host_ && !host_->AttachClient(this)) {
        host_ = nullptr;
      }
    }
    if (!host_) {
      Answer(id, std::nullopt);
      return;
    }
    // Method names are plain identifiers ("Domain.method"), so they need no escaping.
    const std::string message = "{\"id\":" + std::to_string(id) + ",\"method\":\"" + method +
                                "\",\"params\":" + (params_json.empty() ? std::string("{}") : params_json) + "}";
    host_->DispatchProtocolMessage(this, base::as_byte_span(message));
  }

  // content::DevToolsAgentHostClient:
  void DispatchProtocolMessage(content::DevToolsAgentHost* host, base::span<const uint8_t> message) override {
    std::string_view text(reinterpret_cast<const char*>(message.data()), message.size());
    std::optional<base::DictValue> dict = base::JSONReader::ReadDict(text, base::JSON_PARSE_RFC);
    if (!dict) {
      return;
    }
    std::optional<int> id = dict->FindInt("id");
    if (!id) {
      return;  // An event: nobody here asked for them.
    }
    if (dict->Find("error")) {
      Answer(*id, std::nullopt);
      return;
    }
    const base::Value* result = dict->Find("result");
    std::string json = "{}";
    if (result) {
      base::JSONWriter::Write(*result, &json);
    }
    Answer(*id, std::move(json));
  }

  void AgentHostClosed(content::DevToolsAgentHost* host) override {
    host_ = nullptr;
    AnswerAll();
  }

  // OpenArc drives its own pages: Chrome's trusted-client checks are for remote clients.
  bool IsTrusted() override { return true; }
  bool MayReadLocalFiles() override { return true; }
  bool AllowUnsafeOperations() override { return true; }

 private:
  void Answer(int id, std::optional<std::string> result) {
    auto it = pending_.find(id);
    if (it == pending_.end()) {
      return;
    }
    auto [done, context] = it->second;
    pending_.erase(it);
    AnswerLater(done, context, std::move(result));
  }

  void AnswerAll() {
    std::map<int, std::pair<Done, void*>> pending;
    pending.swap(pending_);
    for (auto& [id, reply] : pending) {
      AnswerLater(reply.first, reply.second, std::nullopt);
    }
  }

  base::WeakPtr<content::WebContents> contents_;
  scoped_refptr<content::DevToolsAgentHost> host_;
  std::map<int, std::pair<Done, void*>> pending_;
  // Clear of the ids Chromium's own clients use.
  int next_id_ = 100000;
};

std::map<oa_chrome_page_id, std::unique_ptr<Session>>& Sessions() {
  static base::NoDestructor<std::map<oa_chrome_page_id, std::unique_ptr<Session>>> sessions;
  return *sessions;
}

}  // namespace

void SendDevToolsMethod(oa_chrome_page_id page,
                        content::WebContents* contents,
                        const char* method,
                        const char* params_json,
                        Done done,
                        void* context) {
  if (!contents || !method) {
    AnswerLater(done, context, std::nullopt);
    return;
  }
  std::unique_ptr<Session>& session = Sessions()[page];
  // A page whose contents Chrome replaced gets a session of the new contents.
  if (!session || session->contents() != contents) {
    session = std::make_unique<Session>(contents);
  }
  session->Send(method, params_json ? params_json : "{}", done, context);
}

void ForgetDevToolsSession(oa_chrome_page_id page) {
  Sessions().erase(page);
}

}  // namespace openarc::embed
