// macOS parts of the CEF layer: the framework loader, NSApp as GPUI's application class with
// CEF's protocol, and the view that holds a page inside a GPUI window.

#include "openarc_cef_platform.h"

#import <Cocoa/Cocoa.h>
#import <objc/message.h>
#import <objc/runtime.h>

#include <memory>

#include "include/cef_application_mac.h"
#include "include/wrapper/cef_library_loader.h"

namespace openarc_cef {

namespace {

std::unique_ptr<CefScopedLibraryLoader> g_library_loader;
BOOL g_handling_send_event = NO;

BOOL IsHandlingSendEvent(id self, SEL _cmd) {
  return g_handling_send_event;
}

void SetHandlingSendEvent(id self, SEL _cmd, BOOL handling) {
  g_handling_send_event = handling;
}

void SendEvent(id self, SEL _cmd, NSEvent* event) {
  CefScopedSendingEvent sending_event;
  struct objc_super super_info = {self, [NSApplication class]};
  using SendEventSuper = void (*)(struct objc_super*, SEL, NSEvent*);
  reinterpret_cast<SendEventSuper>(objc_msgSendSuper)(&super_info, _cmd, event);
}

}  // namespace

CefMainArgs PlatformMainArgs(int argc, char** argv) {
  return CefMainArgs(argc, argv);
}

bool PlatformNoSandbox() {
  // The helpers in the app bundle start their own sandbox; the browser process never has one.
  return false;
}

void* PlatformSandboxInfo() {
  return nullptr;
}

CefWindowHandle PlatformWindowHandle(void* parent) {
  return parent;
}

void PlatformPageCreated(CefRefPtr<CefBrowser> browser) {
  NSView* page_view = (__bridge NSView*)browser->GetHost()->GetWindowHandle();
  NSView* container = page_view.superview;
  if (!page_view || !container) {
    return;
  }
  page_view.frame = container.bounds;
  page_view.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
}

bool PlatformRemovePageView(CefRefPtr<CefBrowser> browser) {
  NSView* page_view = (__bridge NSView*)browser->GetHost()->GetWindowHandle();
  if (!page_view) {
    return false;
  }
  [page_view removeFromSuperview];
  return true;
}

void PlatformSetPageBounds(CefRefPtr<CefBrowser> browser, int x, int y, int width, int height) {
  // GPUI places the page's container; the page fills it.
}

}  // namespace openarc_cef



extern "C" {

int oa_cef_execute_process(int argc, char** argv) {
  return -1;
}

bool oa_cef_load_library(void) {
  if (openarc_cef::g_library_loader) {
    return true;
  }
  auto loader = std::make_unique<CefScopedLibraryLoader>();
  if (!loader->LoadInMain()) {
    return false;
  }
  openarc_cef::g_library_loader = std::move(loader);
  return true;
}

bool oa_cef_mac_prepare_application(void) {
  Class application_class = NSClassFromString(@"GPUIApplication");
  if (!application_class) {
    return false;
  }
  if (!class_conformsToProtocol(application_class, @protocol(CefAppProtocol))) {
    class_addMethod(application_class, @selector(isHandlingSendEvent),
                    reinterpret_cast<IMP>(openarc_cef::IsHandlingSendEvent),
                    (std::string(@encode(BOOL)) + "@:").c_str());
    class_addMethod(application_class, @selector(setHandlingSendEvent:),
                    reinterpret_cast<IMP>(openarc_cef::SetHandlingSendEvent),
                    (std::string("v@:") + @encode(BOOL)).c_str());
    class_addMethod(application_class, @selector(sendEvent:),
                    reinterpret_cast<IMP>(openarc_cef::SendEvent), "v@:@");
    class_addProtocol(application_class, @protocol(CefAppProtocol));
  }
  NSApplication* application = [application_class sharedApplication];
  return [application isKindOfClass:application_class];
}

}  // extern "C"
