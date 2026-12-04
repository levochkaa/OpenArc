// Linux parts of the CEF layer: the browser process runs from the shell's executable on CEF's message loop,
// and each page is an X11 window inside a holder the shell places where GPUI lays out its slot.

#include "openarc_cef_platform.h"

#include <X11/Xlib.h>
#include <poll.h>

#include <atomic>
#include <thread>

#include "include/cef_task.h"

#include "Shared/BrowserSchemes.h"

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

}  // namespace

CefMainArgs PlatformMainArgs(int argc, char** argv) {
  return CefMainArgs(argc, argv);
}

bool PlatformNoSandbox() {
  // Chromium's sandbox needs its setuid helper or user namespaces set up for this executable.
  return true;
}

void* PlatformSandboxInfo() {
  return nullptr;
}

CefWindowHandle PlatformWindowHandle(void* parent) {
  return static_cast<CefWindowHandle>(reinterpret_cast<uintptr_t>(parent));
}

void PlatformPageCreated(CefRefPtr<CefBrowser> browser) {}

bool PlatformRemovePageView(CefRefPtr<CefBrowser> browser) {
  // CEF closes the page's own X11 window (its widget, not the GPUI window), which finishes the close; a
  // window destroyed under it would leave the close unfinished.
  return false;
}

void PlatformSetPageBounds(CefRefPtr<CefBrowser> browser, int x, int y, int width, int height) {
  ::Display* display = cef_get_xdisplay();
  const ::Window window = browser->GetHost()->GetWindowHandle();
  if (!display || !window) {
    return;
  }
  if (width <= 0 || height <= 0) {
    XUnmapWindow(display, window);
  } else {
    XMoveResizeWindow(display, window, x, y, static_cast<unsigned>(width), static_cast<unsigned>(height));
    XMapWindow(display, window);
  }
  XFlush(display);
}

}  // namespace openarc_cef

extern "C" {

int oa_cef_execute_process(int argc, char** argv) {
  CefMainArgs main_args(argc, argv);
  return CefExecuteProcess(main_args, new openarc_cef::OtherProcessApp(), nullptr);
}

bool oa_cef_load_library(void) {
  // libcef.so is linked and found beside the executable.
  return true;
}

typedef void (*oa_fd_ready)(void* context);

namespace {

struct FdWatch {
  int fd;
  unsigned interval_ms;
  oa_fd_ready ready;
  void* context;
  std::atomic<bool> pending{false};
};

/// Runs the watcher's callback on CEF's UI thread.
class ReadyTask : public CefTask {
 public:
  ReadyTask(FdWatch* watch, bool tick) : watch_(watch), tick_(tick) {}

  void Execute() override {
    watch_->ready(watch_->context);
    if (tick_) {
      CefPostDelayedTask(TID_UI, new ReadyTask(watch_, true), watch_->interval_ms);
    } else {
      watch_->pending = false;
    }
  }

 private:
  FdWatch* const watch_;
  const bool tick_;
  IMPLEMENT_REFCOUNTING(ReadyTask);
};

}  // namespace

/// Calls `ready` on CEF's UI thread whenever `fd` can be read, and at least every `interval_ms`, for the rest
/// of the process: how GPUI's event loop runs on CEF's. CEF's loop on Linux (Chromium's epoll pump) watches no
/// descriptors of others, so a thread waits on `fd` and posts to it.
void oa_cef_linux_watch_fd(int fd, unsigned interval_ms, oa_fd_ready ready, void* context) {
  auto* watch = new FdWatch{fd, interval_ms, ready, context};
  CefPostDelayedTask(TID_UI, new ReadyTask(watch, true), interval_ms);
  std::thread([watch] {
    while (true) {
      if (watch->pending) {
        std::this_thread::sleep_for(std::chrono::milliseconds(1));
        continue;
      }
      pollfd descriptor = {watch->fd, POLLIN, 0};
      if (poll(&descriptor, 1, 100) > 0 && (descriptor.revents & POLLIN)) {
        watch->pending = true;
        CefPostTask(TID_UI, new ReadyTask(watch, false));
      }
    }
  }).detach();
}

}  // extern "C"
