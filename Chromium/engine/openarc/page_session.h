// A page's own DevTools protocol session, as CEF's SendDevToolsMessage gave the CEF bridge: what
// -[OpenArcChromePage executeDevToolsMethod:params:completion:] uses.
// Based on Cra's page protocol session (https://github.com/VictorKildahl/cra, MIT License).
#ifndef OPENARC_PAGE_SESSION_H_
#define OPENARC_PAGE_SESSION_H_

#import <Foundation/Foundation.h>

#include <map>
#include <set>
#include <string>

#include "base/memory/raw_ptr.h"
#include "base/memory/scoped_refptr.h"
#include "base/values.h"
#include "content/public/browser/devtools_agent_host_client.h"

namespace content {
class DevToolsAgentHost;
class WebContents;
}  // namespace content

namespace openarc {

// The reply's "result" object as JSON, or nil when the method failed; on the main queue.
using ProtocolReply = void (^)(NSString* result);

class PageSession : public content::DevToolsAgentHostClient {
 public:
  explicit PageSession(content::WebContents* contents);
  PageSession(const PageSession&) = delete;
  PageSession& operator=(const PageSession&) = delete;
  ~PageSession() override;

  void Send(const std::string& method, const std::string& params_json, ProtocolReply reply);

  // content::DevToolsAgentHostClient:
  void DispatchProtocolMessage(content::DevToolsAgentHost* host, base::span<const uint8_t> message) override;
  void AgentHostClosed(content::DevToolsAgentHost* host) override;
  bool IsTrusted() override;
  bool MayReadLocalFiles() override;
  bool AllowUnsafeOperations() override;

 private:
  void Answer(int id, NSString* result);
  // Sends a method whose answer nobody waits for, to the page or to one of its frames' sessions.
  void Post(const std::string& method, const std::string& params_json, const std::string& session);
  void TargetAttached(const base::DictValue& params);

  raw_ptr<content::WebContents> contents_;
  scoped_refptr<content::DevToolsAgentHost> host_;
  NSMutableDictionary<NSNumber*, ProtocolReply>* pending_;
  // Clear of the ids Chromium's own clients use.
  int next_id_ = 100000;
  // Chromium keeps media emulation in each renderer, so a cross-site frame in a process of its own never sees
  // what this session set: Apple's sign-in frame stayed white on a page Adaptive Dark Mode had turned dark. The
  // session attaches to each such frame as it starts and sets the page's media emulation there too. Parameters by method, as the page last got them.
  std::map<std::string, std::string> frame_emulation_;
  std::set<std::string> frame_sessions_;
  bool auto_attaching_ = false;
};

}  // namespace openarc

#endif  // OPENARC_PAGE_SESSION_H_
