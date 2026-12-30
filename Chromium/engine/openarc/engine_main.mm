// OpenArcChromeEngineMain: OpenArc's entry into Chrome's framework, and the engine's class methods
// (BrowserChromeEngine.h). Exported by chrome/app/framework.exports (patches/engine-hooks.patch).
// Based on Cra's engine entry (https://github.com/VictorKildahl/cra, MIT License).

#import "chrome/browser/chrome_browser_application_mac.h"

#include <memory>
#include <string>
#include <vector>

#include "base/command_line.h"
#include "base/files/file_path.h"
#include "base/path_service.h"
#include "base/strings/sys_string_conversions.h"
#include "base/time/time.h"
#include "base/trace_event/trace_config.h"
#include "base/version_info/version_info.h"
#include "chrome/browser/browser_process.h"
#include "chrome/browser/chrome_browser_main_extra_parts.h"
#include "chrome/browser/devtools/chrome_devtools_manager_delegate.h"
#include "chrome/browser/lifetime/application_lifetime_desktop.h"
#include "chrome/browser/openarc_engine_hooks.h"
#include "components/keep_alive_registry/keep_alive_types.h"
#include "chrome/common/chrome_paths.h"
#include "chrome/common/chrome_switches.h"
#include "chrome/common/pref_names.h"
#include "components/keep_alive_registry/scoped_keep_alive.h"
#include "components/prefs/pref_service.h"
#include "content/public/browser/frame_rate_throttling.h"
#include "content/public/browser/tracing_controller.h"

#import "openarc/chrome_page.h"
#import "openarc/content_blocking.h"
#import "openarc/page_bridge.h"
#import "openarc/scheme.h"

extern "C" int ChromeMain(int argc, const char** argv);

namespace {

void (^g_ready)(void) = nil;
// Chrome quits when its last window closes; OpenArc's windows aren't Chrome's, so this keeps it running.
ScopedKeepAlive* g_keep_alive = nullptr;

class OpenArcParts : public ChromeBrowserMainExtraParts {
 public:
  void PreProfileInit() override {
    openarc::RegisterScheme();
    openarc::StartPageBridge();
    // Background mode would keep Chrome running for extensions' background pages behind a menu bar icon of its
    // own; OpenArc decides when the app quits, and its extensions run while it does.
    if (PrefService* local_state = g_browser_process->local_state()) {
      local_state->SetBoolean(prefs::kBackgroundModeEnabled, false);
    }
  }
  void PostBrowserStart() override {
    openarc::StartPages();
    g_keep_alive = new ScopedKeepAlive(KeepAliveOrigin::APP_CONTROLLER, KeepAliveRestartOption::DISABLED);
    void (^ready)(void) = g_ready;
    g_ready = nil;
    if (ready) {
      ready();
    }
  }
};

std::unique_ptr<ChromeBrowserMainExtraParts> MakeOpenArcParts() {
  return std::make_unique<OpenArcParts>();
}

}  // namespace

// NSApp: Chrome's application class, which its message pump needs, with Cocoa's own quit. Chrome's
// -terminate: asks its AppController, which OpenArc doesn't have; OpenArc's delegate decides instead.
__attribute__((visibility("default")))
@interface OpenArcChromeApplication : BrowserCrApplication
@end

@implementation OpenArcChromeApplication

- (void)terminate:(id)sender {
  NSApplicationTerminateReply reply = NSTerminateNow;
  if ([self.delegate respondsToSelector:@selector(applicationShouldTerminate:)]) {
    reply = [self.delegate applicationShouldTerminate:self];
  }
  if (reply == NSTerminateNow) {
    chrome::CloseAllBrowsersAndQuit();
  }
}

- (void)cancelTerminate:(id)sender {
}

// VoiceOver would offer a hidden window as a second browser window, with Chrome's toolbar and tabs. AppKit lists every
// window here whatever the window says of itself.
- (NSArray*)accessibilityWindows {
  return openarc::WithoutHostWindows([super accessibilityWindows]);
}

- (NSArray*)accessibilityChildren {
  return openarc::WithoutHostWindows([super accessibilityChildren]);
}

- (NSArray<id<NSAccessibilityElement>>*)accessibilityChildrenInNavigationOrder {
  return openarc::WithoutHostWindows([super accessibilityChildrenInNavigationOrder]);
}

@end

// Exported from the framework (framework.exports), like OpenArcChromeApplication: the app looks both up by name.
__attribute__((visibility("default")))
@interface OpenArcChromeEngine : NSObject <BrowserChromeEngine>
@end

@implementation OpenArcChromeEngine

+ (id<BrowserChromePage>)pageWithURLString:(NSString*)urlString
                               profilePath:(NSString*)profilePath
                                 ephemeral:(BOOL)ephemeral
                                  delegate:(id<BrowserChromePageDelegate>)delegate {
  return [[OpenArcChromePage alloc] initWithURLString:urlString.length ? urlString : @"about:blank"
                                          profilePath:profilePath
                                            ephemeral:ephemeral
                                             delegate:delegate];
}

+ (NSString*)chromiumVersion {
  return @(std::string(version_info::GetVersionNumber()).c_str());
}

+ (void)setBatterySaverActive:(BOOL)active {
  static bool throttled = false;
  if (throttled == static_cast<bool>(active)) {
    return;
  }
  throttled = active;
  if (active) {
    content::StartThrottlingAllFrameSinks(base::Hertz(30));
  } else {
    content::StopThrottlingAllFrameSinks();
  }
}

+ (BOOL)beginTracingWithCategories:(NSString*)categories {
  return content::TracingController::GetInstance()->StartTracing(
      base::trace_event::TraceConfig(base::SysNSStringToUTF8(categories), ""), base::DoNothing());
}

+ (BOOL)endTracingToPath:(NSString*)path completion:(void (^)(void))completion {
  void (^done)(void) = [completion copy];
  return content::TracingController::GetInstance()->StopTracing(content::TracingController::CreateFileEndpoint(
      base::FilePath(base::SysNSStringToUTF8(path)), base::BindOnce(^{
        dispatch_async(dispatch_get_main_queue(), done);
      })));
}

+ (NSInteger)importCookies:(NSArray<NSDictionary<NSString*, id>*>*)cookies
                profilePath:(NSString*)profilePath
                  ephemeral:(BOOL)ephemeral {
  return openarc::ImportCookies(cookies, profilePath, ephemeral);
}

+ (void)copyCookiesOfProfilePath:(NSString*)profilePath
                       ephemeral:(BOOL)ephemeral
                      completion:(void (^)(NSArray<NSDictionary<NSString*, id>*>*))completion {
  openarc::CopyCookies(profilePath, ephemeral, completion);
}

+ (void)setProtectedVideoBridge:(BOOL)on testOrigins:(NSArray<NSString*>*)origins safariUserAgent:(NSString*)agent {
  openarc::SetPageBridgeSettings(on, origins, agent);
}

+ (void)setPasskeyBridge:(BOOL)on {
  openarc::SetPasskeyBridge(on);
}

+ (void)setDownloadDirectory:(NSString*)path {
  openarc::SetDownloadDirectory(path);
}

+ (void)setDownloadDirectoryResolver:(NSString* (^)(NSString*))resolver {
  openarc::SetDownloadDirectoryResolver(resolver);
}

+ (void)setDevToolsDockSide:(NSInteger)side {
  openarc::SetDevToolsDockSide(side);
}

+ (void)cancelDownloadWithID:(NSString*)downloadID {
  openarc::CancelDownload(downloadID);
}

+ (void)acceptInsecureDownloadWithID:(NSString*)downloadID {
  openarc::AcceptInsecureDownload(downloadID);
}

+ (void)setSchemePageProvider:(NSString* _Nullable (^)(NSString*, NSInteger*))provider {
  openarc::SetSchemePageProvider(provider);
}

+ (void)setRequestFilter:(BOOL (^)(NSString*, NSString*, NSString*, NSInteger))filter {
  openarc::SetRequestFilter(filter);
}

+ (void)setProfileRequestFilter:(BOOL (^)(NSString*, NSString*, NSString*, NSInteger, NSString*))filter {
  openarc::SetProfileRequestFilter(filter);
}

+ (void)setUserAgentProvider:(NSString* _Nullable (^)(NSString*, NSString*))provider {
  openarc::SetUserAgentProvider(provider);
}

+ (void)quit {
  openarc::StopPages();
  delete g_keep_alive;
  g_keep_alive = nullptr;
  // Chrome started with --no-startup-window and remote debugging (an automated copy) stays alive for its DevTools
  // client until Browser.close; OpenArc's quit is that explicit close, so the process ends once Chrome has.
  ChromeDevToolsManagerDelegate::AllowBrowserToClose();
  chrome::CloseAllBrowsersAndQuit();
}

@end

extern "C" __attribute__((visibility("default"))) int OpenArcChromeEngineMain(int argc,
                                                                             const char** argv,
                                                                             void (^ready)(void)) {
  g_ready = [ready copy];
  openarc::g_extra_parts_factory = &MakeOpenArcParts;
  openarc::g_embedder_owns_app = true;
  openarc::g_scheme_loader_factory = &openarc::CreateSchemeLoaderFactory;
  openarc::g_url_loader_factory = &openarc::ProxyURLLoaderFactory;
  openarc::g_frame_interfaces = &openarc::ExposePageBridge;
  // Before ChromeMain, which checks that NSApp is Chrome's application class. The class's +initialize reads
  // the command line (the forced text direction), so it exists for that moment; ChromeMain makes its own.
  if (!base::CommandLine::InitializedForCurrentProcess()) {
    base::CommandLine::Init(argc, argv);
  }
  // Crash reports stay in OpenArc's engine folder, not in a Chromium folder of the user's Application Support.
  const base::FilePath user_data =
      base::CommandLine::ForCurrentProcess()->GetSwitchValuePath(switches::kUserDataDir);
  if (user_data.IsAbsolute()) {
    base::PathService::Override(chrome::DIR_CRASH_DUMPS, user_data.Append(FILE_PATH_LITERAL("Crashpad")));
  }
  [OpenArcChromeApplication sharedApplication];
  base::CommandLine::Reset();
  return ChromeMain(argc, argv);
}
