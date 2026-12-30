/*
 * OpenArcLadybirdEngineMain: OpenArc's entry into Ladybird, and the engine's class methods
 * (BrowserLadybirdEngine.h). Ladybird's application runs without windows of its own: OpenArc's windows hold its
 * pages, OpenArc's app delegate decides when to quit, and Ladybird's event loop is AppKit's run loop.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#include <AK/Array.h>
#include <AK/LexicalPath.h>
#include <LibHTTP/Cookie/ParsedCookie.h>
#include <LibWebView/BrowsingSession.h>
#include <LibCore/EventLoop.h>
#include <LibCore/StandardPaths.h>
#include <LibCore/ThreadEventQueue.h>
#include <LibFileSystem/FileSystem.h>
#include <LibHTTP/Cookie/Cookie.h>
#include <LibMain/Main.h>
#include <LibURL/Parser.h>
#include <LibWebCommon/Loader/ContentBlocking.h>
#include <LibWebCommon/Loader/DownloadFilename.h>
#include <LibWebView/Application.h>
#include <LibWebView/CookieJar.h>
#include <LibWebView/FileDownloader.h>
#include <LibWebView/URL.h>
#include <LibWebView/NotificationBackend.h>
#include <LibWebView/Settings.h>
#include <LibWebView/Utilities.h>
#include <LibWebView/ViewImplementation.h>

#import <Application/ClipboardTypes.h>
#import <Application/EventLoopImplementationMacOS.h>
#import <Interface/LadybirdWebView.h>
#import <UniformTypeIdentifiers/UniformTypeIdentifiers.h>
#import <Utilities/Conversions.h>
#import <Utilities/ExternalURLHandler.h>

#import "openarc/ladybird_page.h"

#include <dlfcn.h>
#include <signal.h>
#include <stdlib.h>
#include <unistd.h>

#if !__has_feature(objc_arc)
#    error "This project requires ARC"
#endif

static int s_screenshot_captures = 0;
// The folder downloads go to (BrowserLadybirdEngine's setDownloadDirectory:); empty for the Downloads folder.
static ByteString s_download_directory;
static NSString* (^s_download_directory_resolver)(NSString*);
static bool s_devtools_enabled = false;
// Started inside a process another engine (or WebKit alone) already runs: AppKit's run loop is that engine's, and
// Ladybird's queue is processed from a run loop observer instead of NSApp's application-defined events.
static bool s_hosted = false;
static CFRunLoopObserverRef s_queue_observer = nullptr;

void OpenArc::begin_screenshot_capture() { ++s_screenshot_captures; }
void OpenArc::end_screenshot_capture()
{
    if (s_screenshot_captures > 0)
        --s_screenshot_captures;
}

static NSString* download_state(WebView::FileDownloader::DownloadStatus status)
{
    switch (status) {
    case WebView::FileDownloader::DownloadStatus::InProgress:
    case WebView::FileDownloader::DownloadStatus::Paused:
        return @"inProgress";
    case WebView::FileDownloader::DownloadStatus::Completed:
        return @"completed";
    case WebView::FileDownloader::DownloadStatus::Canceled:
        return @"canceled";
    case WebView::FileDownloader::DownloadStatus::Failed:
        return @"interrupted";
    }
    return @"inProgress";
}

static NSString* download_id(u64 id)
{
    // Never the same as CEF's numbers or WebKit's identifiers.
    return [NSString stringWithFormat:@"ladybird-%llu", id];
}

namespace OpenArc {

// The handler for OpenArc's own addresses a page links to (openarc://, chrome://): they open in the page's tab, as the
// app's own navigations do, rather than going to macOS, which would hand them to whichever OpenArc is the default.
class InternalURLHandler final : public WebView::ExternalURLHandler {
public:
    InternalURLHandler()
        : WebView::ExternalURLHandler("OpenArc"_string, true)
    {
    }

    virtual void launch(URL::URL const&, LaunchCallback callback) const override { callback(true); }
};

// Reports Ladybird's downloads to the tab controller, as the Chrome engine reports Chrome's.
class DownloadsObserver final : public WebView::FileDownloaderObserver {
public:
    AK_ALLOC_WITH_KMALLOC;

    virtual void download_added(WebView::FileDownloader::Download const& download) override { report(download); }
    virtual void download_updated(WebView::FileDownloader::Download const& download) override { report(download); }

    static auto reporter(OpenArcLadybirdPage* page)
    {
        __weak OpenArcLadybirdPage* weak_page = page;
        __weak id<BrowserChromePageDelegate> weak_delegate = page.delegate;
        BOOL ephemeral = page.isEphemeral;
        NSString* profile = ephemeral ? nil : [page.profilePath copy];
        BrowserPrivateDownloadHandler handler = nil;
        if (ephemeral && [page.delegate respondsToSelector:@selector(privateDownloadHandler)])
            handler = [page.delegate.privateDownloadHandler copy];

        return [weak_page, weak_delegate, ephemeral, profile, handler](WebView::FileDownloader::Download const& download) {
            if (ephemeral != (download.is_private == WebView::IsPrivate::Yes))
                return;
            auto info = download_info(download);
            if (profile.length)
                info[@"profilePath"] = profile;
            OpenArcLadybirdPage* source = weak_page;
            id<BrowserChromePageDelegate> delegate = weak_delegate;
            if (source && !source.isClosed && delegate && source.delegate == delegate) {
                [delegate chromePage:source didUpdateDownload:info];
            } else if (ephemeral) {
                if (handler)
                    handler(info);
            } else if (profile.length) {
                [NSNotificationCenter.defaultCenter postNotificationName:@"OpenArcLadybirdProfileDownload" object:profile userInfo:info];
            }
        };
    }

private:
    static void report(WebView::FileDownloader::Download const& download)
    {
        if (download.owner && download.owner->report)
            download.owner->report(download);
    }

    static NSMutableDictionary* download_info(WebView::FileDownloader::Download const& download)
    {
        auto path = Ladybird::string_to_ns_string(download.destination.string());
        return [@{
            @"id" : download_id(download.id),
            @"fileName" : [path lastPathComponent] ?: @"",
            @"url" : Ladybird::string_to_ns_string(download.url.serialize()),
            @"fullPath" : path ?: @"",
            @"receivedBytes" : @(download.downloaded_size),
            @"totalBytes" : @(download.total_size.value_or(0)),
            @"currentSpeed" : @(download.bytes_per_second.value_or(0)),
            @"state" : download_state(download.status),
        } mutableCopy];
    }
};

class Application final : public WebView::Application {
    WEB_VIEW_APPLICATION(Application)

public:
    AK_ALLOC_WITH_KMALLOC;

    // The response may arrive after the page closes. Capture its folder and a weak route before
    // the fetch. The view and the focused window have no part in choosing the destination later.
    static RefPtr<WebView::FileDownloader::DownloadOwner> download_owner(WebView::ViewImplementation const* view)
    {
        auto owner = make_ref_counted<WebView::FileDownloader::DownloadOwner>();
        for (OpenArcLadybirdPage* page in open_pages()) {
            if (!page.webView || &[page.webView view] != view)
                continue;
            auto directory = download_directory(page.profilePath);
            owner->destination = [directory](ByteString const& file) {
                return destination_in(directory, file);
            };
            owner->report = DownloadsObserver::reporter(page);
            return owner;
        }
        owner->destination = [](ByteString const&) -> ErrorOr<LexicalPath> { return Error::from_errno(ECANCELED); };
        return owner;
    }

private:
    // `helpers_path` is the framework's Helpers/, where Ladybird looks for its helper processes; its resources sit in
    // Resources/ beside it.
    explicit Application(Optional<ByteString> helpers_path)
        : WebView::Application(move(helpers_path))
    {
    }

    // OpenArc runs one process per runtime with its own data folder; it neither hands URLs to another Ladybird
    // process nor takes them from one.
    virtual bool should_coordinate_browser_process() const override { return false; }
    virtual bool supports_private_browsing_windows() const override { return true; }
    virtual bool supports_system_menu_bar() const override { return true; }

    // Hosted, the signal is the host's to answer (HostSignalActions).
    virtual void quit_for_signal() override
    {
        if (!s_hosted)
            WebView::Application::quit_for_signal();
    }

    virtual void create_platform_arguments(Core::ArgsParser&) override { }

    virtual Core::EventLoop& create_platform_event_loop() override
    {
        Core::EventLoopManager::install(*new Ladybird::EventLoopManagerMacOS);
        auto& event_loop = WebView::Application::create_platform_event_loop();
        // Hosted, the run loop belongs to the process's other engine: Ladybird must never stop it.
        if (!s_hosted)
            static_cast<Ladybird::EventLoopImplementationMacOS&>(event_loop.impl()).set_main_loop();
        // Ladybird deletes the previous run's session cookies as it opens its database unless its own "restore previous
        // session" setting is on. OpenArc brings its tabs back at launch, so their sign-ins must come back too. This is
        // the only hook between the settings being read and the database being opened.
        if (!settings().restore_previous_session())
            settings().apply_changes(R"({"restorePreviousSession":true})"sv);
        return event_loop;
    }

    virtual NonnullOwnPtr<WebView::NotificationBackend> create_notification_backend() override
    {
        return OpenArc::create_notification_backend();
    }

    // Scrollbars follow macOS's "Show scroll bars" setting: classic scrollbars stay shown, as on the rest of the
    // system, and a click in the track jumps to the spot when "Click in the scroll bar to" says so.
    virtual bool platform_scrollbars_always_shown() const override
    {
        return NSScroller.preferredScrollerStyle == NSScrollerStyleLegacy;
    }

    virtual bool platform_scrollbar_track_press_jumps() const override
    {
        return [[NSUserDefaults standardUserDefaults] boolForKey:@"AppleScrollerPagingBehavior"];
    }

    virtual Optional<String> ui_font_family() const override
    {
        return Ladybird::ns_string_to_string([[NSFont systemFontOfSize:[NSFont systemFontSize]] familyName]);
    }

    virtual Optional<WebView::ViewImplementation&> active_web_view() const override
    {
        if (OpenArcLadybirdPage* page = OpenArc::last_focused_page())
            return [page.webView view];
        return {};
    }

    virtual void open_url_in_new_tab(URL::URL const& url, Web::HTML::ActivateTab activate_tab, WebView::ViewImplementation const* source_view = nullptr) const override
    {
        OpenArcLadybirdPage* source = OpenArc::last_focused_page();
        for (OpenArcLadybirdPage* page in open_pages()) {
            if (source_view && page.webView && &[page.webView view] == source_view)
                source = page;
        }
        OpenArc::open_url_in_new_tab_from_page(source, Ladybird::string_to_ns_string(url.serialize()), activate_tab == Web::HTML::ActivateTab::No);
    }

    // A link the person opens in a new tab: from its menu, or with a middle click or the platform's modifier.
    virtual void open_navigation_in_new_tab(WebView::WebContentPage::NavigationFromPage navigation, Web::HTML::ActivateTab activate_tab, WebView::ViewImplementation const* source_view = nullptr) const override
    {
        open_url_in_new_tab(navigation.descriptor.url, activate_tab, source_view);
    }

    virtual void open_urls_in_new_tabs(ReadonlySpan<URL::URL> urls) const override
    {
        for (auto const& url : urls)
            open_url_in_new_tab(url, Web::HTML::ActivateTab::No);
    }

    virtual void open_url_in_new_window(URL::URL const& url, WebView::IsPrivate) override
    {
        open_url_in_new_tab(url, Web::HTML::ActivateTab::Yes);
    }

    virtual void resolve_external_url_handler(URL::URL const& url, WebView::ExternalURLHandlerCallback callback) const override
    {
        if (url.scheme() == "openarc"sv || url.scheme() == "chrome"sv) {
            NSString* address = Ladybird::string_to_ns_string(url.serialize());
            dispatch_async(dispatch_get_main_queue(), ^{
                [last_focused_page() loadWithUrlString:address];
            });
            callback(make_ref_counted<InternalURLHandler>());
            return;
        }
        Ladybird::resolve_external_url_handler(url, move(callback));
    }

    // Downloads go to the folder chosen in Settings without asking, as on OpenArc's other engines (the Downloads
    // folder until the app names one, or when it is gone), under a name no file there has yet: a link the page follows
    // to a download (DownloadOwner, default_download_directory) and a download it asks for alike. A page capture goes to a
    // temporary file the page reads back.
    virtual ErrorOr<ByteString> default_download_directory() const override
    {
        auto directory = download_directory();
        if (!FileSystem::is_directory(directory))
            return Error::from_errno(ENOENT);
        return directory;
    }

    static ErrorOr<LexicalPath> destination_in(ByteString const& directory, ByteString const& file)
    {
        if (!FileSystem::is_directory(directory))
            return Error::from_errno(ENOENT);
        return LexicalPath { unused_path(directory, Web::sanitize_suggested_download_filename(file).to_byte_string()) };
    }

    virtual NonnullRefPtr<Core::Promise<ByteString>> ask_user_for_download_path(ByteString const& suggestion) const override
    {
        // Ladybird suggests a free path in the downloads directory, or only a file name; the name is what counts here.
        auto file = LexicalPath::basename(suggestion);
        ByteString directory;
        if (s_screenshot_captures > 0 && file.starts_with("screenshot-"sv) && file.ends_with(".png"sv))
            directory = Ladybird::ns_string_to_byte_string(NSTemporaryDirectory());
        else
            directory = download_directory();
        if (!FileSystem::is_directory(directory))
            return Core::Promise<ByteString>::rejected(Error::from_errno(ENOENT));
        return Core::Promise<ByteString>::resolved(unused_path(directory, file));
    }

    static ByteString download_directory(NSString* profile = nil)
    {
        if (s_download_directory_resolver) {
            NSString* path = s_download_directory_resolver(profile.lastPathComponent ?: @"Default");
            if (path.length) {
                auto directory = Ladybird::ns_string_to_byte_string(path);
                if (FileSystem::is_directory(directory))
                    return directory;
            }
            return Core::StandardPaths::downloads_directory();
        }
        if (!s_download_directory.is_empty() && FileSystem::is_directory(s_download_directory))
            return s_download_directory;
        return Core::StandardPaths::downloads_directory();
    }

    static ByteString unused_path(ByteString const& directory, ByteString const& file)
    {
        return WebView::Application::the().file_downloader().free_destination(directory, file).string();
    }

    // The downloads list shows a finished download; no dialog.
    virtual void display_download_confirmation_dialog(StringView, LexicalPath const&) const override { }

    virtual void display_error_dialog(StringView error_message) const override
    {
        auto* alert = [[NSAlert alloc] init];
        [alert setMessageText:Ladybird::string_to_ns_string(error_message)];
        if (NSWindow* window = [NSApp keyWindow])
            [alert beginSheetModalForWindow:window completionHandler:nil];
        else
            [alert runModal];
    }

    virtual Utf16String clipboard_text(ClipboardType) const override
    {
        if (auto* contents = [[NSPasteboard generalPasteboard] stringForType:NSPasteboardTypeString])
            return Ladybird::ns_string_to_utf16_string(contents);
        return {};
    }

    virtual Web::Clipboard::SystemClipboardItem clipboard_item() const override
    {
        Vector<Web::Clipboard::SystemClipboardRepresentation> representations;
        auto* paste_board = [NSPasteboard generalPasteboard];

        auto* file_list = [paste_board readObjectsForClasses:@[ [NSURL class] ]
                                                     options:@{ NSPasteboardURLReadingFileURLsOnlyKey : @YES }];
        for (NSURL* url in file_list) {
            auto file_path = Ladybird::ns_string_to_byte_string([url path]);
            if (auto file = WebView::create_selected_file(file_path); !file.is_error()) {
                if (auto* resource_values = [url resourceValuesForKeys:@[ NSURLContentTypeKey ] error:nil]) {
                    UTType* content_type = resource_values[NSURLContentTypeKey];
                    if (auto* mime_type = [content_type preferredMIMEType])
                        representations.empend(Ladybird::ns_string_to_string(mime_type), file.release_value());
                }
            }
        }

        if (representations.is_empty()) {
            for (NSPasteboardType type : [paste_board types]) {
                auto mime_type = Ladybird::mime_type_for_pasteboard_type(type);
                if (!mime_type.has_value())
                    continue;
                representations.empend(mime_type.release_value(), Ladybird::ns_data_to_string([paste_board dataForType:type]));
            }
        }

        return { move(representations) };
    }

    virtual void insert_clipboard_item(Web::Clipboard::SystemClipboardItem item) override
    {
        auto* paste_board = [NSPasteboard generalPasteboard];
        [paste_board clearContents];
        for (auto const& entry : item.system_clipboard_representations) {
            NSPasteboardType pasteboard_type = Ladybird::pasteboard_type_for_mime_type(entry.name);
            if (!pasteboard_type)
                continue;
            if (auto const* data = entry.data.get_pointer<ByteString>())
                [paste_board setData:Ladybird::string_to_ns_data(*data) forType:pasteboard_type];
        }
    }

    virtual void on_devtools_enabled() const override
    {
        s_devtools_enabled = true;
        WebView::Application::on_devtools_enabled();
    }

    virtual void on_devtools_disabled() const override
    {
        s_devtools_enabled = false;
        WebView::Application::on_devtools_disabled();
    }
};

}

// NSApp while the process runs on Ladybird: Ladybird's events arrive as application-defined events, and
// Cocoa's own quit lets OpenArc's app delegate decide.
__attribute__((visibility("default")))
@interface OpenArcLadybirdApplication : NSApplication
@end

@implementation OpenArcLadybirdApplication

- (void)sendEvent:(NSEvent*)event
{
    if ([event type] == NSEventTypeApplicationDefined) {
        Core::ThreadEventQueue::current().process();
        return;
    }
    [super sendEvent:event];
}

@end

static OwnPtr<OpenArc::Application> s_application;
static OwnPtr<OpenArc::DownloadsObserver> s_downloads_observer;

__attribute__((visibility("default")))
@interface OpenArcLadybirdEngine : NSObject <BrowserLadybirdEngine>
@end

@implementation OpenArcLadybirdEngine

+ (id<BrowserChromePage>)pageWithURLString:(NSString*)urlString
                               profilePath:(NSString*)profilePath
                                 ephemeral:(BOOL)ephemeral
                                  delegate:(id<BrowserChromePageDelegate>)delegate
{
    if (!s_application)
        return nil;
    return [[OpenArcLadybirdPage alloc] initWithURLString:urlString ?: @""
                                              profilePath:profilePath
                                                ephemeral:ephemeral
                                                 delegate:delegate];
}

+ (NSString*)ladybirdVersion
{
    return [NSString stringWithFormat:@"%s-%s", OPENARC_LADYBIRD_VERSION, OPENARC_LADYBIRD_COMMIT];
}

+ (void)setSchemePageProvider:(NSString* _Nullable (^)(NSString*, NSInteger*))provider
{
    OpenArc::set_scheme_page_provider(provider);
}

+ (void)cancelDownloadWithID:(NSString*)downloadID
{
    if (!s_application || ![downloadID hasPrefix:@"ladybird-"])
        return;
    auto id = strtoull([[downloadID substringFromIndex:strlen("ladybird-")] UTF8String], nullptr, 10);
    WebView::Application::the().file_downloader().cancel_download(id);
}

+ (void)setDownloadDirectoryResolver:(NSString* (^)(NSString*))resolver
{
    s_download_directory_resolver = [resolver copy];
}

+ (void)setDownloadDirectory:(NSString*)path
{
    s_download_directory = path.length ? Ladybird::ns_string_to_byte_string(path) : ByteString {};
}

// OpenArc's lists go into Ladybird's own built-in ones of the same lists, so Ladybird's settings page shows them on.
static constexpr Array<Array<StringView, 2>, 3> s_content_blocker_lists { {
    { "ads"sv, "easyList"sv },
    { "trackers"sv, "easyPrivacy"sv },
    { "cookieBanners"sv, "easyListCookie"sv },
} };

+ (void)setContentBlockerLists:(NSDictionary<NSString*, NSString*>*)lists disabledSites:(NSArray<NSString*>*)sites
{
    if (!s_application)
        return;
    auto& settings = WebView::Application::settings();
    auto directory = LexicalPath::join(WebView::Application::profile().paths().data, "ContentBlocking/Lists"sv).string();
    [NSFileManager.defaultManager createDirectoryAtPath:Ladybird::string_to_ns_string(directory)
                            withIntermediateDirectories:YES
                                             attributes:nil
                                                  error:nil];
    JsonObject built_in_lists;
    JsonObject rewritten_lists;
    for (auto const& entry : s_content_blocker_lists) {
        auto kind = Ladybird::string_to_ns_string(entry[0]);
        auto identifier = entry[1];
        NSString* text = lists[kind];
        bool rewritten = false;
        if (text != nil) {
            auto* path = Ladybird::string_to_ns_string(LexicalPath::join(directory, ByteString::formatted("{}.txt", identifier)).string());
            NSData* data = [text dataUsingEncoding:NSUTF8StringEncoding];
            if (![[NSData dataWithContentsOfFile:path] isEqualToData:data]) {
                [data writeToFile:path atomically:YES];
                rewritten = true;
            }
        }
        auto list = settings.content_blocker_list(identifier);
        if (!list.has_value())
            continue;
        built_in_lists.set(identifier, text != nil);
        // A list in use whose text changed: Ladybird reads lists again only when its settings change.
        if (list->enabled && text != nil && rewritten)
            rewritten_lists.set(identifier, false);
    }
    JsonArray disabled_sites;
    for (NSString* site in sites)
        disabled_sites.must_append(Ladybird::ns_string_to_string(site));

    // Ladybird takes a change to its settings as the part of their JSON that changed, applies it at once and hands the
    // lists to every page's process. It brings the sites to the form it compares them in.
    auto apply = [&](JsonObject blockers) {
        JsonObject changes;
        changes.set("contentBlockers"sv, move(blockers));
        settings.apply_changes(changes.serialized());
    };
    if (!rewritten_lists.is_empty()) {
        JsonObject blockers;
        blockers.set("builtInLists"sv, move(rewritten_lists));
        apply(move(blockers));
    }
    JsonObject blockers;
    blockers.set("enabled"sv, lists.count > 0);
    blockers.set("disabledSites"sv, move(disabled_sites));
    blockers.set("builtInLists"sv, move(built_in_lists));
    apply(move(blockers));
}

+ (NSInteger)importCookies:(NSArray<NSDictionary<NSString*, id>*>*)cookies
{
    if (!s_application)
        return 0;
    auto& jar = *WebView::Application::default_session().cookie_jar;
    NSInteger stored = 0;
    for (NSDictionary* cookie in cookies) {
        NSString* url_string = cookie[@"url"];
        NSString* name = cookie[@"name"];
        if (![url_string isKindOfClass:[NSString class]] || ![name isKindOfClass:[NSString class]])
            continue;
        auto url = URL::Parser::basic_parse(Ladybird::ns_string_to_string(url_string));
        if (!url.has_value())
            continue;
        auto* line = [NSMutableString stringWithFormat:@"%@=%@", name, cookie[@"value"] ?: @""];
        if (NSString* host = cookie[@"host"]; [host isKindOfClass:[NSString class]] && [host hasPrefix:@"."])
            [line appendFormat:@"; Domain=%@", host];
        [line appendFormat:@"; Path=%@", cookie[@"path"] ?: @"/"];
        if (NSNumber* expires = cookie[@"expires"]; [expires isKindOfClass:[NSNumber class]] && expires.doubleValue > 0) {
            auto* formatter = [[NSDateFormatter alloc] init];
            formatter.locale = [NSLocale localeWithLocaleIdentifier:@"en_US_POSIX"];
            formatter.timeZone = [NSTimeZone timeZoneWithAbbreviation:@"GMT"];
            formatter.dateFormat = @"EEE, dd MMM yyyy HH:mm:ss 'GMT'";
            [line appendFormat:@"; Expires=%@", [formatter stringFromDate:[NSDate dateWithTimeIntervalSince1970:expires.doubleValue]]];
        }
        if ([cookie[@"secure"] boolValue])
            [line appendString:@"; Secure"];
        if ([cookie[@"httpOnly"] boolValue])
            [line appendString:@"; HttpOnly"];
        if (NSString* same_site = cookie[@"sameSite"]; [same_site isKindOfClass:[NSString class]] && same_site.length > 0)
            [line appendFormat:@"; SameSite=%@", same_site];
        auto parsed = HTTP::Cookie::parse_cookie(*url, Ladybird::ns_string_to_string(line));
        if (!parsed.has_value())
            continue;
        jar.set_cookie(*url, *parsed, HTTP::Cookie::Source::Http, {}, HTTP::Cookie::SameSiteContext::same_site());
        ++stored;
    }
    return stored;
}

+ (void)quit
{
    if (!s_application)
        return;
    WebView::Application::the().file_downloader().pause_active_downloads();
    // Hosted, the other engine ends the run loop; Ladybird's helpers end with their connections when the process does.
    if (s_hosted)
        return;
    Core::EventLoop::current().quit(0);
}

@end

bool OpenArc::devtools_enabled() { return s_devtools_enabled; }

// Ladybird's application takes SIGINT and SIGTERM for itself as it starts. Hosted, it has no run loop to end, so the host
// would never quit on them: its own actions come back once the application is there.
class HostSignalActions {
public:
    HostSignalActions()
    {
        for (size_t i = 0; i < s_signals.size(); ++i)
            VERIFY(sigaction(s_signals[i], nullptr, &m_actions[i]) == 0);
    }

    ~HostSignalActions()
    {
        for (size_t i = 0; i < s_signals.size(); ++i)
            VERIFY(sigaction(s_signals[i], &m_actions[i], nullptr) == 0);
    }

private:
    static constexpr Array<int, 2> s_signals { SIGINT, SIGTERM };
    Array<struct sigaction, 2> m_actions {};
};

// Creates Ladybird's application: its switches (--ladybird-… from the app's launch) plus its profile in OpenArc's
// data folder. Ladybird's helpers, libraries and resources sit inside this framework: Helpers/, Libraries/ and
// Resources/.
static bool create_application(int argc, char const** argv, char const* data_path)
{
    AK::set_rich_debug_enabled(false);

    Dl_info info {};
    if (dladdr(reinterpret_cast<void*>(&create_application), &info) == 0 || info.dli_fname == nullptr)
        return false;
    auto framework_directory = LexicalPath { info.dli_fname }.parent();
    auto helpers_path = LexicalPath::join(framework_directory.string(), "Helpers"sv).string();

    Vector<StringView> arguments;
    for (int i = 0; i < argc; ++i)
        arguments.append(StringView { argv[i], strlen(argv[i]) });
    auto profile_argument = ByteString::formatted("--profile-path={}", data_path);
    arguments.append(profile_argument.view());

    Main::Arguments main_arguments {
        .argc = static_cast<int>(arguments.size()),
        .argv = const_cast<char**>(argv),
        .strings = arguments.span(),
    };

    auto application = OpenArc::Application::create(main_arguments, Optional<ByteString> { helpers_path });
    if (application.is_error()) {
        warnln("OpenArc: Ladybird did not start: {}", application.error());
        return false;
    }
    s_application = application.release_value();
    WebView::Application::the().file_downloader().owner_for_view = OpenArc::Application::download_owner;
    s_downloads_observer = make<OpenArc::DownloadsObserver>();
    // Each site's answer to a permission request comes from OpenArc's prompt (OpenArcLadybirdPage), so Ladybird asks
    // rather than deciding by itself.
    JsonObject permissions;
    for (auto name : Web::Permissions::PERMISSION_NAMES) {
        if (WebView::Application::settings().permission_policy(name) == WebView::PermissionPolicy::Ask)
            continue;
        JsonObject permission;
        permission.set("policy"sv, "ask"sv);
        permissions.set(Web::Permissions::to_string(name), move(permission));
    }
    if (!permissions.is_empty())
        WebView::Application::settings().apply_changes(permissions.serialized());
    // Scrollbars show or fade as the "Show scroll bars" setting changes (platform_scrollbars_always_shown()).
    static id scroller_style_observer = nil;
    if (scroller_style_observer == nil) {
        scroller_style_observer = [NSNotificationCenter.defaultCenter addObserverForName:NSPreferredScrollerStyleDidChangeNotification
                                                                                  object:nil
                                                                                   queue:NSOperationQueue.mainQueue
                                                                              usingBlock:^(NSNotification*) {
                                                                                  if (s_application)
                                                                                      WebView::Application::the().platform_scrollbar_visibility_changed();
                                                                              }];
    }
    return true;
}

extern "C" __attribute__((visibility("default"))) int OpenArcLadybirdEngineMain(int argc, char const** argv, char const* data_path, void (^ready)(void));
extern "C" int OpenArcLadybirdEngineMain(int argc, char const** argv, char const* data_path, void (^ready)(void))
{
    [OpenArcLadybirdApplication sharedApplication];
    if (!create_application(argc, argv, data_path))
        return 1;

    // Ladybird's services are up once the run loop turns; the app starts in its first turn, as on CEF.
    dispatch_async(dispatch_get_main_queue(), ^{
        if (ready)
            ready();
    });

    auto result = WebView::Application::the().execute();
    // The process ends right after; the application is kept, as when hosted. A SIGTERM stops the loop while pages
    // are still open, and destroying the application then crashed: their connections close after Application::the()
    // is gone. The helpers end with their connections, and ProcessReaper ends any that stay.
    (void)s_downloads_observer.leak_ptr();
    (void)s_application.leak_ptr();
    if (result.is_error()) {
        warnln("OpenArc: Ladybird stopped: {}", result.error());
        return 1;
    }
    return result.value();
}

extern "C" __attribute__((visibility("default"))) int OpenArcLadybirdEngineStart(int argc, char const** argv, char const* data_path);
extern "C" int OpenArcLadybirdEngineStart(int argc, char const** argv, char const* data_path)
{
    if (s_application)
        return 0;
    VERIFY(CFRunLoopGetCurrent() == CFRunLoopGetMain());
    s_hosted = true;
    HostSignalActions host_signal_actions;
    if (!create_application(argc, argv, data_path)) {
        s_hosted = false;
        return 1;
    }
    // What execute() sets up before it runs the loop, which the host runs instead.
    auto& application = WebView::Application::the();
    application.set_media_session_platform_backend(application.create_media_session_platform_backend());
    // Ladybird posts its events to its thread queue and wakes the run loop; NSApp is the host's, so the queue is
    // processed each time the loop turns.
    s_queue_observer = CFRunLoopObserverCreateWithHandler(kCFAllocatorDefault, kCFRunLoopBeforeWaiting | kCFRunLoopBeforeSources, true, 0, ^(CFRunLoopObserverRef, CFRunLoopActivity) {
        Core::ThreadEventQueue::current().process();
    });
    CFRunLoopAddObserver(CFRunLoopGetMain(), s_queue_observer, kCFRunLoopCommonModes);
    // The host's exit runs static destructors after its run loop and Ladybird's thread queue are gone; destroying the
    // application then crashed in its helpers' teardown. Registered after those destructors, this runs before them
    // and keeps the application to the end; the helpers end with their connections.
    atexit([] {
        (void)s_downloads_observer.leak_ptr();
        (void)s_application.leak_ptr();
    });
    return 0;
}
