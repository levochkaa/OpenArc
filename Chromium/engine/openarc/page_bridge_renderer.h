// OpenArc's scripts in the renderer of Chrome's engine: what CEF's renderer installs in a page's main world
// (Sources/Helper/RendererProcessApp.cc), with the page bridge (page_bridge.mojom) in place of CEF's process
// messages. Chrome's renderer client calls these (patches/page-bridge.patch).
#ifndef OPENARC_PAGE_BRIDGE_RENDERER_H_
#define OPENARC_PAGE_BRIDGE_RENDERER_H_

namespace content {
class RenderFrame;
}

namespace openarc {

// The renderer process starts: it takes the app's settings from the browser.
void StartPageBridgeRenderer();

// A frame is made: its new documents get the scripts.
void AttachPageBridge(content::RenderFrame* frame);

}  // namespace openarc

#endif  // OPENARC_PAGE_BRIDGE_RENDERER_H_
