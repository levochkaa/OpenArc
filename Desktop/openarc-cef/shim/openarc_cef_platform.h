// What each platform does for openarc_cef.cc: openarc_cef_mac.mm, openarc_cef_win.cc and
// openarc_cef_linux.cc define these.

#ifndef OPENARC_DESKTOP_OPENARC_CEF_PLATFORM_H_
#define OPENARC_DESKTOP_OPENARC_CEF_PLATFORM_H_

#include "include/cef_app.h"
#include "include/cef_browser.h"
#include "openarc_cef.h"

namespace openarc_cef {

CefMainArgs PlatformMainArgs(int argc, char** argv);
/// The sandbox needs a helper linked with CEF's sandbox library; the shell's processes run without it
/// where it has none.
bool PlatformNoSandbox();
void* PlatformSandboxInfo();
/// The page's parent as CEF names a window: an NSView, an HWND or an X11 window id.
CefWindowHandle PlatformWindowHandle(void* parent);
/// Fits a new page's view to its parent.
void PlatformPageCreated(CefRefPtr<CefBrowser> browser);
/// Takes a closing page's view out of the shell's window; true when there was one.
bool PlatformRemovePageView(CefRefPtr<CefBrowser> browser);
void PlatformSetPageBounds(CefRefPtr<CefBrowser> browser, int x, int y, int width, int height);

CefRefPtr<CefBrowser> BrowserForPage(oa_page_id page);
CefRefPtr<CefApp> CreateBrowserProcessApp();

}  // namespace openarc_cef

#endif  // OPENARC_DESKTOP_OPENARC_CEF_PLATFORM_H_
