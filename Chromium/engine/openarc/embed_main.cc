// OpenArc's Chrome engine on Windows and Linux: Chrome owns the process and its UI loop, and once the browser has
// started it loads the GPUI shell's library and hands it the page interface (openarc_embed.h). See embed_main.h.

#include "openarc/embed_main.h"

#include <memory>
#include <string>
#include <vector>

#include "base/command_line.h"
#include "base/compiler_specific.h"
#include "base/files/file_path.h"
#include "base/functional/bind.h"
#include "base/logging.h"
#include "base/native_library.h"
#include "base/no_destructor.h"
#include "base/time/time.h"
#include "base/timer/timer.h"
#include "build/build_config.h"
#include "chrome/browser/chrome_browser_main_extra_parts.h"
#include "chrome/browser/devtools/chrome_devtools_manager_delegate.h"
#include "chrome/browser/lifetime/application_lifetime.h"
#include "chrome/browser/openarc_engine_hooks.h"
#include "chrome/browser/profiles/profile_manager.h"
#include "components/keep_alive_registry/keep_alive_types.h"
#include "components/keep_alive_registry/scoped_keep_alive.h"
#include "content/public/common/content_switches.h"
#include "openarc/embed_content_blocking.h"
#include "openarc/embed_display_share.h"
#include "openarc/embed_extensions.h"
#include "openarc/embed_notifications.h"
#include "openarc/embed_page.h"
#include "openarc/embed_picture_in_picture.h"
#include "openarc/openarc_embed.h"

#if BUILDFLAG(IS_POSIX)
#include "base/files/file_descriptor_watcher_posix.h"
#endif
#if BUILDFLAG(IS_WIN)
#include "base/strings/utf_string_conversions.h"
#endif

namespace openarc {

namespace {

constexpr char kShellSwitch[] = "openarc-shell";

// Chrome quits when its last window closes; its windows are never shown here, so this keeps it running until the
// shell quits.
ScopedKeepAlive* g_keep_alive = nullptr;
base::NativeLibrary g_shell = nullptr;

struct FdWatch {
#if BUILDFLAG(IS_POSIX)
  std::unique_ptr<base::FileDescriptorWatcher::Controller> controller;
#endif
  base::RepeatingTimer timer;
};

std::vector<std::unique_ptr<FdWatch>>& FdWatches() {
  static base::NoDestructor<std::vector<std::unique_ptr<FdWatch>>> watches;
  return *watches;
}

// The shell's functions live in its library, outside Chrome, so control-flow integrity's indirect-call check would
// stop calls to them.
DISABLE_CFI_ICALL void RunShellCallback(void (*ready)(void*), void* context) {
  ready(context);
}

DISABLE_CFI_ICALL int RunShellAttach(oa_chrome_shell_attach_fn attach,
                                     const oa_chrome_api* api,
                                     int argc,
                                     const char* const* argv) {
  return attach(api, argc, argv);
}

void WatchFd(int fd, uint32_t interval_ms, void (*ready)(void*), void* context) {
  auto run = base::BindRepeating(&RunShellCallback, ready, base::Unretained(context));
  auto watch = std::make_unique<FdWatch>();
#if BUILDFLAG(IS_POSIX)
  watch->controller = base::FileDescriptorWatcher::WatchReadable(fd, run);
#endif
  watch->timer.Start(FROM_HERE, base::Milliseconds(interval_ms ? interval_ms : 16), run);
  FdWatches().push_back(std::move(watch));
}

void Quit() {
  embed::CloseAllPages([] {
    FdWatches().clear();
    delete g_keep_alive;
    g_keep_alive = nullptr;
    // With --no-startup-window and remote debugging, Chrome waits for its DevTools client's Browser.close; the
    // shell's quit is that close.
    ChromeDevToolsManagerDelegate::AllowBrowserToClose();
    chrome::AttemptExit();
  });
}

constexpr oa_chrome_api kApi = {
    OA_CHROME_EMBED_VERSION, &embed::SetEvents,        &embed::ReserveKey,        &embed::CreatePage,
    &embed::LoadPage,        &embed::CommandPage,      &embed::SetPageHidden,     &embed::SetPageFocus,
    &embed::SetPageBounds,   &embed::ClosePage,        &Quit,                     &WatchFd,
    &embed::AttachPage,      &embed::FindInPage,       &embed::StopFindingInPage, &embed::SetPageMuted,
    &embed::AnswerPermission, &embed::FillPassword,      &embed::CancelDownload,    &embed::SetDownloadDirectory,
    &embed::InstalledExtensions, &embed::RunExtensionAction, &embed::RemoveExtension, &embed::FreeString,
    &embed::RendererProcessID, &embed::ExitPageFullscreen, &embed::ControlMedia, &embed::SetMediaVolume,
    &embed::SetPictureInPicture, &embed::EvaluateInPage, &embed::ContextCommand, &embed::SavePage,
    &embed::ZoomLevel, &embed::SetZoomLevel, &embed::PageContentSetting, &embed::SetPageContentSetting,
    &embed::AnswerDialog, &embed::SetRequestFilter, &embed::AnswerLogin, &embed::PrintPage,
    &embed::PageDevTools, &embed::CreatePageInProfile, &embed::SetMoreEvents, &embed::ClickNotification,
    &embed::CloseNotification, &embed::PictureInPictureCommand, &embed::PictureInPictureFrames,
    &embed::SetPictureInPictureFrame, &embed::ClearReservedKeys, &embed::AnswerDisplayMedia,
    &embed::ShareTabInstead, &embed::SetExtensionEnabled, &embed::DownloadPageImage, &embed::SetProfileRequestFilter,
#if BUILDFLAG(IS_LINUX)
    &embed::PageFrame, &embed::PageInput, &embed::PageScale, &embed::SetClipboardSink,
    &embed::PageFrameSerial, &embed::PageSetOccluded,
#else
    nullptr, nullptr, nullptr, nullptr, nullptr, nullptr,
#endif
    &embed::SetPageFrame,    &embed::AcceptInsecureDownload,
};

// An experimental shell would call its v13 slots on any engine >= 13 and send its
// own event layout even on v12. Limit both directions before its attach runs.
constexpr oa_chrome_api kLegacyApi = [] {
  auto api = kApi;
  api.version = 12;
  api.set_more_events = &embed::SetLegacyMoreEvents;
  return api;
}();

class EmbedParts : public ChromeBrowserMainExtraParts {
 public:
  void PostBrowserStart() override {
    g_keep_alive = new ScopedKeepAlive(KeepAliveOrigin::APP_CONTROLLER, KeepAliveRestartOption::DISABLED);
    // The browser loaded the start-up profile before it started.
    Profile* profile = ProfileManager::GetLastUsedProfileIfLoaded();
    if (!profile) {
      LOG(ERROR) << "OpenArc: no profile loaded";
      Quit();
      return;
    }
    embed::SetProfile(profile);

    const base::CommandLine& command_line = *base::CommandLine::ForCurrentProcess();
    const base::FilePath library = command_line.GetSwitchValuePath(kShellSwitch);
    base::NativeLibraryLoadError error;
    g_shell = base::LoadNativeLibrary(library, &error);
    if (!g_shell) {
      LOG(ERROR) << "OpenArc: cannot load the shell " << library << ": " << error.ToString();
      Quit();
      return;
    }
    auto attach = reinterpret_cast<oa_chrome_shell_attach_fn>(
        base::GetFunctionPointerFromNativeLibrary(g_shell, OA_CHROME_SHELL_ATTACH));
    if (!attach) {
      LOG(ERROR) << "OpenArc: the shell " << library << " has no " << OA_CHROME_SHELL_ATTACH;
      Quit();
      return;
    }
    std::vector<std::string> arguments;
    for (const auto& argument : command_line.argv()) {
#if BUILDFLAG(IS_WIN)
      arguments.push_back(base::WideToUTF8(argument));
#else
      arguments.push_back(argument);
#endif
    }
    std::vector<const char*> pointers;
    for (const std::string& argument : arguments) {
      pointers.push_back(argument.c_str());
    }
    const auto* api = base::GetFunctionPointerFromNativeLibrary(g_shell, OA_CHROME_SHELL_V14) ? &kApi : &kLegacyApi;
    if (RunShellAttach(attach, api, static_cast<int>(pointers.size()), pointers.data()) != 0) {
      LOG(ERROR) << "OpenArc: the shell did not start";
      Quit();
    }
  }
};

}  // namespace

void PrepareEmbedding() {
  const base::CommandLine& command_line = *base::CommandLine::ForCurrentProcess();
  if (command_line.HasSwitch(switches::kProcessType) || !command_line.HasSwitch(kShellSwitch)) {
    return;
  }
  embed::InstallNotificationBridge();
  embed::InstallPictureInPicture();
  embed::InstallDisplayShare();
  g_extra_parts_factory = []() -> std::unique_ptr<ChromeBrowserMainExtraParts> {
    return std::make_unique<EmbedParts>();
  };
}

}  // namespace openarc
