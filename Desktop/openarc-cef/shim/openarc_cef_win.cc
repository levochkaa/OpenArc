// Windows parts of the CEF layer: the browser process runs from the shell's executable, and each page is
// a child window of the page holder the shell gives it (openarc-native).

#include "openarc_cef_platform.h"

#include <windows.h>

#include "Shared/BrowserSchemes.h"
#include "include/cef_task.h"

namespace openarc_cef {

namespace {

/// CEF's other processes: they register the same schemes as the browser process.
class OtherProcessApp : public CefApp {
 public:
  void OnRegisterCustomSchemes(CefRawPtr<CefSchemeRegistrar> registrar) override {
    shared::RegisterOpenArcCustomSchemes(registrar);
  }

 private:
  IMPLEMENT_REFCOUNTING(OtherProcessApp);
};

/// Destroys a closing page's window after CEF's callback returns.
class DestroyWindowTask : public CefTask {
 public:
  explicit DestroyWindowTask(HWND window) : window_(window) {}
  void Execute() override { DestroyWindow(window_); }

 private:
  const HWND window_;
  IMPLEMENT_REFCOUNTING(DestroyWindowTask);
};

void FitToParent(HWND page) {
  HWND parent = GetParent(page);
  RECT bounds = {};
  if (parent && GetClientRect(parent, &bounds)) {
    SetWindowPos(page, nullptr, 0, 0, bounds.right - bounds.left, bounds.bottom - bounds.top,
                 SWP_NOZORDER | SWP_NOACTIVATE);
  }
}

}  // namespace

CefMainArgs PlatformMainArgs(int argc, char** argv) {
  return CefMainArgs(GetModuleHandleW(nullptr));
}

bool PlatformNoSandbox() {
  // The sandbox needs CEF's bootstrap executable; the shell runs its processes without it for now.
  return true;
}

void* PlatformSandboxInfo() {
  return nullptr;
}

CefWindowHandle PlatformWindowHandle(void* parent) {
  return static_cast<HWND>(parent);
}

void PlatformPageCreated(CefRefPtr<CefBrowser> browser) {
  FitToParent(browser->GetHost()->GetWindowHandle());
}

bool PlatformRemovePageView(CefRefPtr<CefBrowser> browser) {
  HWND page = browser->GetHost()->GetWindowHandle();
  if (!page) {
    return false;
  }
  ShowWindow(page, SW_HIDE);
  // Destroying the page's window finishes the close; not from inside CEF's callback.
  CefPostTask(TID_UI, new DestroyWindowTask(page));
  return true;
}

void PlatformSetPageBounds(CefRefPtr<CefBrowser> browser, int x, int y, int width, int height) {
  SetWindowPos(browser->GetHost()->GetWindowHandle(), nullptr, x, y, width, height,
               SWP_NOZORDER | SWP_NOACTIVATE);
}

}  // namespace openarc_cef

extern "C" {

int oa_cef_execute_process(int argc, char** argv) {
  CefMainArgs main_args(GetModuleHandleW(nullptr));
  return CefExecuteProcess(main_args, new openarc_cef::OtherProcessApp(), nullptr);
}

bool oa_cef_load_library(void) {
  // libcef.dll is linked and sits beside the executable.
  return true;
}

}  // extern "C"
