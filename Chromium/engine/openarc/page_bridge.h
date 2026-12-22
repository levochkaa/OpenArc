// The browser's side of the page bridge (page_bridge.mojom): what OpenArc's scripts in a page post, the app's
// answers to a frame, and the settings every renderer installs the scripts by. Based on Ardia's page channel
// (https://github.com/ardia-browser/ardia, Apache License 2.0).
#ifndef OPENARC_PAGE_BRIDGE_H_
#define OPENARC_PAGE_BRIDGE_H_

#import <Foundation/Foundation.h>

#include <string>

namespace blink {
class AssociatedInterfaceRegistry;
}
namespace content {
class RenderFrameHost;
}

namespace openarc {

// openarc_engine_hooks.h's g_frame_interfaces: a frame may bind the page bridge.
void ExposePageBridge(content::RenderFrameHost& frame, blink::AssociatedInterfaceRegistry& registry);

// Sends the settings to every renderer, now and as each one starts. Browser process, before any page.
void StartPageBridge();

// The app's settings for the scripts (BrowserChromeEngine.h, setPageBridgeSettings:).
void SetPageBridgeSettings(BOOL protectedVideoBridge, NSArray<NSString*>* testOrigins, NSString* safariUserAgent);

// Whether pages' passkey requests go to the app (BrowserChromeEngine.h, setPasskeyBridge:).
void SetPasskeyBridge(BOOL on);

// Hands `json` to the script of `channel` in the frame's current document.
void DeliverToFrame(content::RenderFrameHost* frame, const std::string& channel, const std::string& json);

}  // namespace openarc

#endif  // OPENARC_PAGE_BRIDGE_H_
