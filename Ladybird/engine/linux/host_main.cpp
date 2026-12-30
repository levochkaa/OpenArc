/*
 * openarc-ladybird: OpenArc's Ladybird engine on Linux (docs/ladybird-engine.md). A process of its own beside the GPUI
 * shell, which plays the part of Ladybird's Hub, as OpenArc's layer does inside the Mac app: it runs Ladybird's
 * application and a view for each page. On X11 a child window presents the page and receives input. On Wayland the
 * shell presents the page and sends input. The shell drives it over a socket (`--openarc-fd=N`), one JSON
 * object per line each way: commands ("c") from the shell, events ("e") back (Desktop/openarc-shell/src/engine/
 * ladybird_host.rs). On Wayland a frame event is followed by its packed BGRA pixels.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#include <AK/Array.h>
#include <AK/Base64.h>
#include <AK/HashMap.h>
#include <AK/JsonArray.h>
#include <AK/JsonObject.h>
#include <AK/JsonValue.h>
#include <AK/LexicalPath.h>
#include <AK/Math.h>
#include <AK/NonnullOwnPtr.h>
#include <AK/String.h>
#include <AK/Utf16String.h>
#include <AK/Utf8View.h>
#include <LibCore/AnonymousBuffer.h>
#include <LibCore/Directory.h>
#include <LibCore/EventLoop.h>
#include <LibCore/File.h>
#include <LibCore/Notifier.h>
#include <LibCore/Promise.h>
#include <LibCore/Resource.h>
#include <LibCore/StandardPaths.h>
#include <LibCore/Timer.h>
#include <LibFileSystem/FileSystem.h>
#include <LibGfx/Bitmap.h>
#include <LibGfx/ImageFormats/PNGWriter.h>
#include <LibGfx/Palette.h>
#include <LibGfx/SystemTheme.h>
#include <LibMain/Main.h>
#include <LibURL/Parser.h>
#include <LibURL/URL.h>
#include <LibWebCommon/Loader/ContentBlocking.h>
#include <LibWebCommon/Loader/DownloadFilename.h>
#include <LibWebCommon/UIEvents/KeyCode.h>
#include <LibWebCommon/UIEvents/PhysicalKey.h>
#include <LibWebCommon/WebView/Debugger.h>
#include <LibWebView/Application.h>
#include <LibWebView/CanonicalTraversable.h>
#include <LibWebView/FileDownloader.h>
#include <LibWebView/Settings.h>
#include <LibWebView/URL.h>
#include <LibWebView/ContextMenuRequest.h>
#include <LibWebView/NotificationBackend.h>
#include <LibWebView/Utilities.h>
#include <LibWebView/ViewImplementation.h>
#include <LibWebCommon/HTML/SelectItem.h>
#include <LibWebCommon/Clipboard/SystemClipboard.h>
#include <LibWebView/WebContentPage.h>

#include "host_keys.h"
#include "x11_surface.h"

#include <errno.h>
#include <stdlib.h>
#include <string.h>
#ifndef AK_OS_WINDOWS
#    include <fcntl.h>
#    include <signal.h>
#    include <unistd.h>
#endif

#ifdef AK_OS_WINDOWS
// Last, as Ladybird's headers ask of it.
#    include <AK/Windows.h>
#endif

namespace OpenArcHost {

// The bit the shell's Ladybird page ids carry; pages Ladybird opens itself (window.open) take ids from a range of
// their own below it.
static constexpr u64 LADYBIRD_PAGE_TAG = 2ull << 40;
static constexpr u64 OPENED_PAGE_RANGE = 1ull << 32;

static bool s_dark = false;
static bool s_offscreen = false;
static double s_scale = 1.0;
// The folder downloads go to; empty for the Downloads folder.
static ByteString s_download_directory;
static int s_screenshot_captures = 0;

// MARK: - The channel to the shell

#ifdef AK_OS_WINDOWS
// On Windows the channel is a TCP connection on the loopback interface (the shell's listener; see main), so it reads
// and writes as a socket. A call that would block reports EAGAIN, as on Linux.
static intptr_t channel_read(int fd, char* buffer, size_t size)
{
    auto count = recv(static_cast<SOCKET>(fd), buffer, static_cast<int>(size), 0);
    if (count == SOCKET_ERROR) {
        errno = WSAGetLastError() == WSAEWOULDBLOCK ? EAGAIN : EIO;
        return -1;
    }
    return count;
}

static intptr_t channel_write(int fd, u8 const* bytes, size_t size)
{
    auto count = ::send(static_cast<SOCKET>(fd), reinterpret_cast<char const*>(bytes), static_cast<int>(size), 0);
    if (count == SOCKET_ERROR) {
        errno = WSAGetLastError() == WSAEWOULDBLOCK ? EAGAIN : EIO;
        return -1;
    }
    return count;
}

static void wait_for_channel() { Sleep(1); }
#else
static intptr_t channel_read(int fd, char* buffer, size_t size) { return ::read(fd, buffer, size); }
static intptr_t channel_write(int fd, u8 const* bytes, size_t size) { return ::write(fd, bytes, size); }
static void wait_for_channel() { usleep(1000); }
#endif

class Channel {
public:
    explicit Channel(int fd)
        : m_fd(fd)
    {
        m_notifier = Core::Notifier::construct(Core::Notifier::Kind::Socket, static_cast<Core::Notifier::NativeHandle>(fd), Core::Notifier::Type::Read);
        m_notifier->on_activation = [this] { read_available(); };
    }

    void send(JsonObject const& object)
    {
        auto line = ByteString::formatted("{}\n", object.serialized());
        send_bytes(line.bytes());
    }

    void send_bytes(ReadonlyBytes bytes)
    {
        size_t written = 0;
        while (written < bytes.size()) {
            auto result = channel_write(m_fd, bytes.data() + written, bytes.size() - written);
            if (result < 0) {
                if (errno == EINTR)
                    continue;
                if (errno == EAGAIN) {
                    // The shell reads on a thread of its own; it catches up.
                    wait_for_channel();
                    continue;
                }
                return;
            }
            written += static_cast<size_t>(result);
        }
    }

    Function<void(JsonObject const&)> on_message;
    Function<void()> on_closed;

private:
    void read_available()
    {
        char buffer[65536];
        for (;;) {
            auto count = channel_read(m_fd, buffer, sizeof(buffer));
            if (count < 0) {
                if (errno == EINTR)
                    continue;
                if (errno == EAGAIN)
                    break;
                count = 0;
            }
            if (count == 0) {
                m_notifier->set_enabled(false);
                if (on_closed)
                    on_closed();
                return;
            }
            m_pending.append(buffer, static_cast<size_t>(count));
            if (static_cast<size_t>(count) < sizeof(buffer))
                break;
        }
        for (;;) {
            auto bytes = m_pending.bytes();
            Optional<size_t> newline;
            for (size_t i = 0; i < bytes.size(); ++i) {
                if (bytes[i] == '\n') {
                    newline = i;
                    break;
                }
            }
            if (!newline.has_value())
                break;
            auto line = StringView { bytes.slice(0, *newline) };
            auto parsed = JsonValue::from_string(line);
            auto rest = MUST(ByteBuffer::copy(bytes.slice(*newline + 1)));
            m_pending = move(rest);
            if (parsed.is_error() || !parsed.value().is_object()) {
                warnln("openarc-ladybird: a line from the shell is not a JSON object");
                continue;
            }
            if (on_message)
                on_message(parsed.value().as_object());
        }
    }

    int m_fd { -1 };
    RefPtr<Core::Notifier> m_notifier;
    ByteBuffer m_pending;
};

static Channel* s_channel = nullptr;

static void emit(StringView name, JsonObject object = {})
{
    if (!s_channel)
        return;
    object.set("e"sv, name);
    s_channel->send(object);
}

static JsonValue id_value(u64 id)
{
    // Ids stay below 2^53, so a JSON number keeps them.
    return JsonValue { static_cast<double>(id) };
}

// JSON takes ByteString's text as a view: JsonValue has no ByteString constructor.
static JsonValue text_value(ByteString const& text)
{
    return JsonValue { text.view() };
}

static u64 get_id(JsonObject const& object, StringView key)
{
    if (auto value = object.get_double_with_precision_loss(key); value.has_value() && *value >= 0)
        return static_cast<u64>(*value);
    return 0;
}

static ByteString get_text(JsonObject const& object, StringView key)
{
    if (auto value = object.get_string(key); value.has_value())
        return value->to_byte_string();
    return {};
}

static bool get_flag(JsonObject const& object, StringView key)
{
    return object.get_bool(key).value_or(false);
}

static double get_number(JsonObject const& object, StringView key, double fallback = 0)
{
    return object.get_double_with_precision_loss(key).value_or(fallback);
}

// MARK: - Palette

static Core::AnonymousBuffer create_system_palette()
{
    auto theme_file = s_dark ? "Dark"sv : "Default"sv;
    auto theme_ini = MUST(Core::Resource::load_from_uri(MUST(String::formatted("resource://themes/{}.ini", theme_file))));
    auto theme = Gfx::load_system_theme(theme_ini->filesystem_path()).release_value_but_fixme_should_propagate_errors();
    auto palette_impl = Gfx::PaletteImpl::create_with_anonymous_buffer(theme);
    auto palette = Gfx::Palette(move(palette_impl));
    palette.set_flag(Gfx::FlagRole::IsDark, s_dark);
    palette.set_color(Gfx::ColorRole::Selection, Gfx::Color(128, 188, 254, 153));
    palette.set_color(Gfx::ColorRole::LightSelection, Gfx::Color(128, 188, 254, 153));
    palette.set_color(Gfx::ColorRole::DarkSelection, Gfx::Color(63, 99, 139, 153));
    palette.set_color(Gfx::ColorRole::InactiveSelection, Gfx::Color(183, 183, 183, 153));
    return theme;
}

// MARK: - A page's view

// A page's view in this process, which plays the part of Ladybird's Hub: it holds the tab's pages, as the Hub's View
// does, and shows their frames itself in its X11 window.
class PageView final : public WebView::ViewImplementation {
public:
    AK_ALLOC_WITH_KMALLOC;

    static NonnullOwnPtr<PageView> create(WebView::IsPrivate is_private)
    {
        return adopt_own(*new PageView(is_private));
    }

    void initialize(Optional<WebView::CanonicalTraversable&> traversable = {})
    {
        MUST(initialize_tab(Web::HTML::VisibilityState::Hidden, traversable));
        set_presents_from_cpu_memory(true);
    }

    void set_viewport(Gfx::IntSize device_size)
    {
        if (device_size == m_viewport_size)
            return;
        m_viewport_size = device_size;
        handle_resize();
    }

    void set_scale(double scale)
    {
        if (scale == m_device_pixel_ratio)
            return;
        m_device_pixel_ratio = scale;
        handle_resize();
    }

    void update_palette()
    {
        set_page_background_color_to_system_canvas(s_dark);
        m_system_theme = create_system_palette();
        update_system_theme(m_system_theme);
    }

    struct Frame {
        RefPtr<Gfx::Bitmap const> bitmap;
        Gfx::IntSize size;
    };

    Optional<Frame> frame()
    {
        auto frame = backing_stores().displayed_frame();
        if (!frame.has_value() || !frame->shared_image_buffer)
            return {};
        auto bitmap = frame->shared_image_buffer->bitmap_if_present();
        if (!bitmap)
            return {};
        return Frame { bitmap, frame->size };
    }

    Function<void()> on_state_change;
    Function<void(WebView::ContextMenuRequest)> on_context_menu;

private:
    explicit PageView(WebView::IsPrivate is_private)
        : WebView::ViewImplementation(is_private)
        , m_system_theme(create_system_palette())
    {
        m_device_pixel_ratio = s_scale;
        m_maximum_frames_per_second = 60.0;
        int width = 0;
        int height = 0;
        OpenArcX11::screen_size(width, height);
        if (width > 0 && height > 0) {
            Web::DevicePixelRect screen { 0, 0, width, height };
            m_screen_rects = ScreenRects { .rects = { screen }, .available_rects = { screen }, .main_screen_index = 0 };
        }
        set_page_background_color_to_system_canvas(s_dark);
    }

    virtual Core::AnonymousBuffer system_theme() override { return m_system_theme; }
    virtual Optional<ScreenRects> screen_rects() const override { return m_screen_rects; }
    virtual Web::DevicePixelSize viewport_size() const override { return m_viewport_size.to_type<Web::DevicePixels>(); }
    // The window's coordinates are device pixels already.
    virtual Gfx::IntPoint to_content_position(Gfx::IntPoint widget_position) const override { return widget_position; }
    virtual Gfx::IntPoint to_widget_position(Gfx::IntPoint content_position) const override { return content_position; }
    virtual void did_change_state() override
    {
        if (on_state_change)
            on_state_change();
    }
    // ViewImplementation's default reads its cached item. GPUI owns the clipboard
    // and may have copied something since the last write by a Ladybird page.
    virtual void read_clipboard_item(Function<void(Web::Clipboard::SystemClipboardItem)> on_read) const override
    {
        WebView::Application::the().read_clipboard_item(move(on_read));
    }
    virtual void did_request_context_menu(WebView::ContextMenuRequest request) override
    {
        if (on_context_menu)
            on_context_menu(move(request));
    }

    Core::AnonymousBuffer m_system_theme;
    Optional<ScreenRects> m_screen_rects;
    Gfx::IntSize m_viewport_size { 800, 600 };
};

// MARK: - Pages

struct PendingConsole {
    u64 request { 0 };
    String source;
};

struct Page {
    AK_ALLOC_WITH_KMALLOC;

    Page(u64 id, NonnullOwnPtr<PageView> view)
        : id(id)
        , view(move(view))
    {
    }

    u64 id { 0 };
    NonnullOwnPtr<PageView> view;
    u64 window { 0 };
    bool frame_dirty { true };
    unsigned pressed_buttons { 0 };
    bool hidden { true };
    bool is_private { false };
    bool closed { false };
    bool fullscreen { false };
    // The page had the keyboard last: a page in element fullscreen takes it back when the shell's relayout maps its
    // window again (X gives the focus to the parent when a window it was in goes away).
    bool wants_focus { false };
    bool reported_back { false };
    bool reported_forward { false };
    Gfx::IntSize size { 800, 600 };
    // An openarc:// page keeps its address while Ladybird shows the app's HTML for it.
    Optional<String> scheme_url;
    // The latest request for each picker, which the shell answers by number. An answer to one Ladybird has withdrawn
    // must not go to the next.
    u64 select_request { 0 };
    u64 file_request { 0 };
    u64 color_request { 0 };
    // One console input in flight, so scripts run in the order they came.
    Vector<PendingConsole> console_queue;
    bool console_in_flight { false };
    u64 console_generation { 0 };
    Optional<Utf16String> last_find;
    // What the page's last context menu was asked over, for the command the shell's menu sends back.
    Optional<WebView::ContextMenuRequest> context_request;
};

// What a drop carries for the view once the page is done with it: its addresses, which the tab loads when the page
// takes none of them (as the Mac app's view does), and the plain text dragged from another app (Windows), which goes
// into the text field it was dropped on.
struct DragData : public Web::BrowserInputData {
    DragData(Vector<URL::URL> urls, String text)
        : urls(move(urls))
        , text(move(text))
    {
    }

    Vector<URL::URL> urls;
    String text;
};

static HashMap<u64, NonnullOwnPtr<Page>> s_pages;
static u64 s_next_opened_page = 1;
static u64 s_last_focused_page = 0;
// Keys the shell keeps from pages: key name and modifiers, with the shell's id for each.
struct ReservedKey {
    ByteString key;
    unsigned modifiers { 0 };
    u64 id { 0 };
};
static Vector<ReservedKey> s_reserved_keys;
static Vector<ReservedKey> s_unhandled_keys;

// Only real key-downs receive this tag, which stays in the browser while WebContent processes the key.
struct ShortcutData final : public Web::BrowserInputData {
    explicit ShortcutData(u64 shortcut_id)
        : id(shortcut_id)
    {
    }

    u64 id;
};

// Pending answers from the shell.
static HashMap<u64, WebView::PermissionPromptCallback> s_permission_answers;
static u64 s_next_prompt = 1;
static HashMap<ByteString, bool> s_site_decisions;
struct PendingDialog {
    u64 page { 0 };
    int kind { 0 };
};
static HashMap<u64, PendingDialog> s_dialogs;
static u64 s_next_dialog = 1;

static Page* page_with_id(u64 id)
{
    auto it = s_pages.find(id);
    if (it == s_pages.end() || it->value->closed)
        return nullptr;
    return it->value.ptr();
}

static Page* page_with_window(u64 window)
{
    for (auto& entry : s_pages) {
        if (entry.value->window == window && !entry.value->closed)
            return entry.value.ptr();
    }
    return nullptr;
}

static Page* page_with_view(WebView::ViewImplementation const& view)
{
    for (auto& entry : s_pages) {
        if (entry.value->view.ptr() == &view && !entry.value->closed)
            return entry.value.ptr();
    }
    return nullptr;
}

static JsonObject page_object(Page const& page)
{
    JsonObject object;
    object.set("page"sv, id_value(page.id));
    return object;
}

static ByteString display_url(Page const& page)
{
    if (page.scheme_url.has_value())
        return page.scheme_url->to_byte_string();
    return page.view->url().serialize().to_byte_string();
}

static JsonObject navigation_history(Page const& page)
{
    // Ladybird lists each direction nearest first, without titles, as on macOS.
    JsonArray entries;
    auto append_step = [&](URL::URL const& url) {
        auto address = url.serialize();
        JsonObject entry;
        entry.set("url"sv, address);
        entry.set("title"sv, address);
        entries.must_append(move(entry));
    };
    auto back = page.view->session_history_traversal_items(-1);
    for (size_t i = back.size(); i > 0; --i)
        append_step(back[i - 1].url);
    JsonObject current;
    current.set("url"sv, text_value(display_url(page)));
    current.set("title"sv, page.view->title().to_utf8_but_should_be_ported_to_utf16());
    entries.must_append(move(current));
    for (auto const& item : page.view->session_history_traversal_items(1))
        append_step(item.url);

    JsonObject history;
    history.set("currentIndex"sv, static_cast<i64>(back.size()));
    history.set("entries"sv, move(entries));
    return history;
}

static void paint_page(Page& page)
{
    if (s_offscreen) {
        page.frame_dirty = true;
        return;
    }
    if (!page.window || page.hidden)
        return;
    auto frame = page.view->frame();
    auto background = s_dark ? 0x1e1e1eu : 0xffffffu;
    if (!frame.has_value()) {
        OpenArcX11::paint(page.window, nullptr, 0, 0, 0, background);
        return;
    }
    auto const& bitmap = *frame->bitmap;
    auto width = min(frame->size.width(), bitmap.width());
    auto height = min(frame->size.height(), bitmap.height());
    OpenArcX11::paint(page.window, bitmap.scanline_u8(0), width, height, static_cast<int>(bitmap.pitch()), background);
}

#ifndef AK_OS_WINDOWS
// One GPUI readback at a time per visible page. Send only the displayed rectangle:
// a reusable backing store can have larger rows and pixels from a previous document.
static void send_frame(Page* page, u64 request)
{
    JsonObject reply;
    reply.set("id"sv, id_value(request));
    if (page && page->frame_dirty && !page->hidden) {
        if (auto frame = page->view->frame(); frame.has_value()) {
            auto const& bitmap = *frame->bitmap;
            auto width = min(frame->size.width(), bitmap.width());
            auto height = min(frame->size.height(), bitmap.height());
            if (width > 0 && height > 0 && static_cast<u64>(width) * height <= 32 * 1024 * 1024) {
                reply.set("w"sv, width);
                reply.set("h"sv, height);
                emit("frame"sv, move(reply));
                auto row = static_cast<size_t>(width) * 4;
                if (bitmap.pitch() == row) {
                    s_channel->send_bytes({ bitmap.scanline_u8(0), row * height });
                } else {
                    for (int y = 0; y < height; ++y)
                        s_channel->send_bytes({ bitmap.scanline_u8(y), row });
                }
                page->frame_dirty = false;
                return;
            }
        }
    }
    emit("frame"sv, move(reply));
}
#endif

static void report_navigation_state(Page& page)
{
    auto can_go_back = page.view->can_navigate_back();
    auto can_go_forward = page.view->can_navigate_forward();
    JsonObject object = page_object(page);
    object.set("loading"sv, page.view->is_loading());
    object.set("back"sv, can_go_back);
    object.set("forward"sv, can_go_forward);
    emit("loading"sv, move(object));
    page.reported_back = can_go_back;
    page.reported_forward = can_go_forward;
}

static void report_address(Page& page)
{
    JsonObject object = page_object(page);
    object.set("url"sv, text_value(display_url(page)));
    emit("address"sv, move(object));
}

static void report_title(Page& page)
{
    JsonObject object = page_object(page);
    object.set("title"sv, page.view->title().to_utf8_but_should_be_ported_to_utf16());
    emit("title"sv, move(object));
}

static Optional<ByteBuffer> encode_png(Gfx::Bitmap const& bitmap)
{
    auto png = Gfx::PNGWriter::encode(bitmap);
    if (png.is_error())
        return {};
    return png.release_value();
}

static Optional<String> png_base64(Gfx::Bitmap const& bitmap)
{
    auto png = encode_png(bitmap);
    if (!png.has_value())
        return {};
    auto text = encode_base64(png->bytes());
    if (text.is_error())
        return {};
    return text.release_value();
}

// A part of the page's current frame (`fraction`: x, y, width, height of the frame, 0 to 1), `pixel_width` wide (0 for
// its own size).
static RefPtr<Gfx::Bitmap> frame_picture(Page& page, Gfx::FloatRect fraction, double pixel_width)
{
    auto frame = page.view->frame();
    if (!frame.has_value())
        return {};
    auto const& bitmap = *frame->bitmap;
    auto frame_width = min(frame->size.width(), bitmap.width());
    auto frame_height = min(frame->size.height(), bitmap.height());
    Gfx::IntRect crop {
        static_cast<int>(fraction.x() * frame_width),
        static_cast<int>(fraction.y() * frame_height),
        max(1, static_cast<int>(fraction.width() * frame_width)),
        max(1, static_cast<int>(fraction.height() * frame_height)),
    };
    crop.intersect({ 0, 0, frame_width, frame_height });
    if (crop.is_empty())
        return {};
    auto width = pixel_width > 0 ? max(1, static_cast<int>(pixel_width)) : crop.width();
    auto height = max(1, static_cast<int>(static_cast<double>(crop.height()) * width / crop.width()));
    auto picture = Gfx::Bitmap::create(Gfx::BitmapFormat::BGRA8888, Gfx::AlphaType::Premultiplied, { width, height });
    if (picture.is_error())
        return {};
    auto result = picture.release_value();
    // A box filter where the picture is smaller, the nearest pixel where it is larger.
    double step_x = static_cast<double>(crop.width()) / width;
    double step_y = static_cast<double>(crop.height()) / height;
    for (int y = 0; y < height; ++y) {
        auto* row = result->scanline(y);
        int source_y0 = crop.y() + static_cast<int>(y * step_y);
        int source_y1 = max(source_y0 + 1, min(crop.y() + static_cast<int>((y + 1) * step_y), crop.bottom()));
        for (int x = 0; x < width; ++x) {
            int source_x0 = crop.x() + static_cast<int>(x * step_x);
            int source_x1 = max(source_x0 + 1, min(crop.x() + static_cast<int>((x + 1) * step_x), crop.right()));
            u32 sum[4] {};
            u32 count = 0;
            for (int sy = source_y0; sy < source_y1; ++sy) {
                auto const* source = bitmap.scanline(sy);
                for (int sx = source_x0; sx < source_x1; ++sx) {
                    auto pixel = source[sx];
                    sum[0] += pixel & 0xff;
                    sum[1] += (pixel >> 8) & 0xff;
                    sum[2] += (pixel >> 16) & 0xff;
                    sum[3] += (pixel >> 24) & 0xff;
                    ++count;
                }
            }
            if (count == 0)
                count = 1;
            // The frame is opaque.
            row[x] = (sum[0] / count) | ((sum[1] / count) << 8) | ((sum[2] / count) << 16) | 0xff000000u;
        }
    }
    return result;
}

static void close_page(Page& page);

// MARK: - Console input

static String console_result_as_json(WebView::DebuggerValue const& result)
{
    switch (result.type) {
    case WebView::DebuggerValueType::String:
        return JsonValue { result.text.to_utf8() }.serialized();
    case WebView::DebuggerValueType::Number:
        return JsonValue { result.number_value }.serialized();
    case WebView::DebuggerValueType::Boolean:
        return result.boolean_value ? "true"_string : "false"_string;
    case WebView::DebuggerValueType::Null:
        return "null"_string;
    case WebView::DebuggerValueType::Undefined:
    case WebView::DebuggerValueType::Uninitialized:
        return R"({"type":"undefined"})"_string;
    case WebView::DebuggerValueType::BigInt:
        return R"({"type":"BigInt"})"_string;
    case WebView::DebuggerValueType::Object:
        return R"({"type":"object"})"_string;
    }
    VERIFY_NOT_REACHED();
}

static void answer_console(u64 request, Optional<String> text)
{
    JsonObject object;
    object.set("id"sv, id_value(request));
    if (text.has_value())
        object.set("text"sv, *text);
    else
        object.set("text"sv, JsonValue {});
    object.set("ok"sv, text.has_value());
    emit("console"sv, move(object));
}

static void run_next_console_input(Page& page);

static void finish_console_input(u64 page_id, u64 generation, u64 request, Optional<String> text)
{
    auto* page = page_with_id(page_id);
    if (page && page->console_in_flight && page->console_generation == generation) {
        page->console_in_flight = false;
        answer_console(request, move(text));
        run_next_console_input(*page);
    } else if (!page) {
        answer_console(request, {});
    }
}

static void run_next_console_input(Page& page)
{
    if (page.console_in_flight || page.console_queue.is_empty() || page.closed)
        return;
    auto input = page.console_queue.take_first();
    page.console_in_flight = true;
    auto generation = ++page.console_generation;
    auto page_id = page.id;
    auto request = input.request;
    // The answer goes on after this turn.
    page.view->js_console_input(input.source, [page_id, generation, request](ErrorOr<WebView::DebuggerValue> result) {
        auto text = result.is_error() ? Optional<String> {} : console_result_as_json(result.value());
        Core::deferred_invoke([page_id, generation, request, text = move(text)]() mutable {
            finish_console_input(page_id, generation, request, move(text));
        });
    });
    // A script that throws or does not parse, or a page too busy, answers nothing in time.
    auto timer = Core::Timer::create_single_shot(AK::Duration::from_seconds(2), [page_id, generation, request] {
        finish_console_input(page_id, generation, request, {});
    });
    timer->start();
    // The timer keeps itself until it fires.
    (void)timer.leak_ref();
}

// MARK: - Permissions and dialogs

static StringView permission_kind(Web::Permissions::PermissionName name)
{
    switch (name) {
    case Web::Permissions::PermissionName::Camera:
        return "camera"sv;
    case Web::Permissions::PermissionName::Geolocation:
        return "location"sv;
    case Web::Permissions::PermissionName::Microphone:
        return "microphone"sv;
    case Web::Permissions::PermissionName::Notifications:
        return "notifications"sv;
    default:
        return {};
    }
}

// A page in full screen hides the address: the person must see which site asks.
static void leave_fullscreen_to_ask(Page& page)
{
    if (page.fullscreen)
        page.view->exit_fullscreen();
}

static void request_dialog(Page& page, int kind, URL::Origin const& origin, Utf16String const& message, Utf16String const& default_text)
{
    leave_fullscreen_to_ask(page);
    auto id = s_next_dialog++;
    s_dialogs.set(id, { page.id, kind });
    JsonObject object = page_object(page);
    object.set("dialog"sv, id_value(id));
    object.set("kind"sv, kind);
    object.set("message"sv, message.to_utf8_but_should_be_ported_to_utf16());
    object.set("default"sv, default_text.to_utf8_but_should_be_ported_to_utf16());
    object.set("origin"sv, text_value(origin.serialize().to_byte_string()));
    emit("dialog"sv, move(object));
}

// MARK: - Setting up a page

static Page& add_page(u64 id, NonnullOwnPtr<PageView> view, bool is_private);

static String const& open_child_page(Page& opener, Web::HTML::ActivateTab activate_tab, WebView::CanonicalTraversable& traversable)
{
    auto id = LADYBIRD_PAGE_TAG | OPENED_PAGE_RANGE | s_next_opened_page++;
    auto view = PageView::create(opener.is_private ? WebView::IsPrivate::Yes : WebView::IsPrivate::No);
    auto& page = add_page(id, move(view), opener.is_private);
    page.view->initialize(traversable);
    JsonObject object;
    object.set("opener"sv, id_value(opener.id));
    object.set("page"sv, id_value(id));
    object.set("url"sv, ""sv);
    object.set("background"sv, activate_tab == Web::HTML::ActivateTab::No);
    emit("opened"sv, move(object));
    return page.view->handle();
}

// Text dragged from another app and dropped where the page left it alone: into the text field under the drop, at its
// caret (a rich text field's at the drop), as the person typed it; a dragged link dropped anywhere else opens in the
// tab. LibWeb's drag data takes only files from outside the page, so the page's own drop handler sees no text.
static void drop_text(Page& page, Web::DevicePixelPoint position, String const& text, Optional<URL::URL> const& link)
{
    auto scale = page.view->device_pixel_ratio() * page.view->zoom_level();
    auto x = position.x().value() / scale;
    auto y = position.y().value() / scale;
    auto link_text = link.has_value() && (link->scheme() == "http"sv || link->scheme() == "https"sv) ? link->serialize() : String {};
    auto script = MUST(String::formatted(R"~~~((function (x, y, text, link) {{
    let target = document.elementFromPoint(x, y);
    while (target && target.shadowRoot) {{
        const inner = target.shadowRoot.elementFromPoint(x, y);
        if (!inner || inner === target)
            break;
        target = inner;
    }}
    const field = target instanceof HTMLTextAreaElement
        || (target instanceof HTMLInputElement && /^(text|search|url|tel|password)$/.test(target.type));
    if (field && !target.disabled && !target.readOnly) {{
        target.focus();
        const end = target.value.length;
        target.setRangeText(text, target.selectionStart ?? end, target.selectionEnd ?? end, "end");
        target.dispatchEvent(new InputEvent("input", {{ bubbles: true, inputType: "insertFromDrop", data: text }}));
        return;
    }}
    if (target && target.isContentEditable) {{
        target.focus();
        const caret = document.caretPositionFromPoint ? document.caretPositionFromPoint(x, y) : null;
        if (caret)
            getSelection().collapse(caret.offsetNode, caret.offset);
        document.execCommand("insertText", false, text);
        return;
    }}
    if (link)
        location.assign(link);
}})({}, {}, {}, {}))~~~",
        x, y, JsonValue { text }.serialized(), JsonValue { link_text }.serialized()));
    page.view->run_javascript(script);
}

// A select element's list shows in the shell's menu, at the element, in points from the page's top left.
static void show_select_menu(u64 id, Gfx::IntRect select_rect, Vector<Web::HTML::SelectItem> items)
{
    auto* page = page_with_id(id);
    if (!page)
        return;
    // A text field's <datalist> suggestions come the same way, on each key typed. They need a list that leaves the
    // keyboard with the field; the shell's menu would take it.
    if (!items.is_empty() && items.first().has<Web::HTML::DataListSuggestion>()) {
        page->view->select_dropdown_closed({});
        return;
    }
    auto scale = page->view->device_pixel_ratio();
    JsonArray list;
    auto add_option = [&](Web::HTML::SelectItemOption const& option, bool in_group) {
        JsonObject item;
        item.set("id"sv, static_cast<i64>(option.id));
        item.set("label"sv, option.label.to_utf8_but_should_be_ported_to_utf16());
        item.set("selected"sv, option.selected);
        item.set("disabled"sv, option.disabled);
        item.set("indent"sv, in_group);
        list.must_append(move(item));
    };
    for (auto const& item : items) {
        item.visit(
            [&](Web::HTML::SelectItemOption const& option) { add_option(option, false); },
            [&](Web::HTML::SelectItemOptionGroup const& group) {
                JsonObject header;
                header.set("header"sv, group.label.to_utf8_but_should_be_ported_to_utf16());
                list.must_append(move(header));
                for (auto const& option : group.items)
                    add_option(option, true);
            },
            [&](Web::HTML::SelectItemSeparator const&) {
                JsonObject separator;
                separator.set("separator"sv, true);
                list.must_append(move(separator));
            },
            [&](Web::HTML::DataListSuggestion const&) {});
    }
    JsonObject object = page_object(*page);
    object.set("x"sv, select_rect.x() / scale);
    object.set("y"sv, (select_rect.y() + select_rect.height()) / scale);
    object.set("request"sv, id_value(++page->select_request));
    object.set("width"sv, round_to<int>(select_rect.width() / scale));
    object.set("items"sv, move(list));
    emit("select"sv, move(object));
}

// Takes down the dialogs the shell shows for the page.
static void withdraw_dialogs(u64 id)
{
    for (auto& entry : s_dialogs) {
        if (entry.value.page != id)
            continue;
        JsonObject object;
        object.set("page"sv, id_value(id));
        object.set("dialog"sv, id_value(entry.key));
        emit("dialog_closed"sv, move(object));
    }
    s_dialogs.remove_all_matching([id](auto, auto const& dialog) { return dialog.page == id; });
}

static void set_up_callbacks(Page& page)
{
    auto& view = *page.view;
    auto id = page.id;

    view.on_ready_to_paint = [id] {
        if (auto* page = page_with_id(id))
            paint_page(*page);
    };

    view.on_new_web_view = [id](auto activate_tab, auto, WebView::CanonicalTraversable& traversable) -> String {
        auto* page = page_with_id(id);
        if (!page)
            return {};
        return open_child_page(*page, activate_tab, traversable);
    };

    // As the Mac's layer reports a finished load: the state, then the address and title the page ended at (a navigation
    // that turned into a download leaves them as they were), then the state again, which the shell's scripts after a
    // load wait for.
    view.on_loading_state_change = [id](bool loading) {
        if (auto* page = page_with_id(id)) {
            report_navigation_state(*page);
            report_address(*page);
            report_title(*page);
            if (!loading)
                report_navigation_state(*page);
        }
    };

    view.on_url_change = [id](URL::URL const& url) {
        auto* page = page_with_id(id);
        if (!page)
            return;
        auto serialized = url.serialize();
        if (page->scheme_url.has_value() && !serialized.starts_with_bytes("about:"sv) && !serialized.starts_with_bytes("data:"sv))
            page->scheme_url.clear();
        report_address(*page);
        report_navigation_state(*page);
    };

    view.on_title_change = [id](Utf16String const&) {
        if (auto* page = page_with_id(id))
            report_title(*page);
    };

    view.on_favicon_change = [id](Optional<Gfx::Bitmap const&> bitmap, Optional<URL::URL const&>) {
        auto* page = page_with_id(id);
        if (!page)
            return;
        JsonObject object = page_object(*page);
        if (bitmap.has_value()) {
            auto text = png_base64(*bitmap);
            if (!text.has_value())
                return;
            object.set("url"sv, MUST(String::formatted("data:image/png;base64,{}", *text)));
        } else {
            object.set("url"sv, ""sv);
        }
        emit("favicon"sv, move(object));
    };

    view.on_link_hover = [id](URL::URL const& url) {
        auto* page = page_with_id(id);
        if (!page)
            return;
        JsonObject object = page_object(*page);
        object.set("url"sv, url.serialize());
        emit("status"sv, move(object));
    };
    view.on_link_unhover = [id] {
        auto* page = page_with_id(id);
        if (!page)
            return;
        JsonObject object = page_object(*page);
        object.set("url"sv, ""sv);
        emit("status"sv, move(object));
    };

    // window.close() asks the tab to close; the shell's window stays.
    view.on_close = [id] {
        if (auto* page = page_with_id(id))
            emit("close_requested"sv, page_object(*page));
    };

    // A page moves, sizes, minimizes or raises no window of the shell's.
    view.on_activate_tab = nullptr;
    view.on_reposition_window = nullptr;
    view.on_resize_window = nullptr;
    view.on_maximize_window = nullptr;
    view.on_minimize_window = nullptr;
    view.on_restore_window = nullptr;

    view.on_fullscreen_window = [id] {
        auto* page = page_with_id(id);
        if (!page)
            return;
        page->fullscreen = true;
        page->view->set_is_fullscreen(Web::ViewportIsFullscreen::Yes);
        JsonObject object = page_object(*page);
        object.set("v"sv, true);
        emit("fullscreen"sv, move(object));
    };
    view.on_exit_fullscreen_window = [id] {
        auto* page = page_with_id(id);
        if (!page)
            return;
        page->fullscreen = false;
        page->view->set_is_fullscreen(Web::ViewportIsFullscreen::No);
        JsonObject object = page_object(*page);
        object.set("v"sv, false);
        emit("fullscreen"sv, move(object));
    };

    view.on_find_in_page = [id](size_t current_match_index, Optional<size_t> const& total_match_count) {
        auto* page = page_with_id(id);
        if (!page)
            return;
        auto total = total_match_count.value_or(0);
        JsonObject object = page_object(*page);
        object.set("matches"sv, static_cast<i64>(total));
        object.set("active"sv, total > 0 ? static_cast<i64>(current_match_index + 1) : 0);
        emit("find"sv, move(object));
    };

    view.on_tab_indicator_change = [id](WebView::TabIndicator indicator, bool visible) {
        auto* page = page_with_id(id);
        if (!page || indicator != WebView::TabIndicator::PlayingAudio)
            return;
        JsonObject object = page_object(*page);
        object.set("playing"sv, visible);
        object.set("audible"sv, visible && page->view->page_mute_state() != Web::HTML::MuteState::Muted);
        emit("media"sv, move(object));
    };

    view.on_cursor_change = [id](Gfx::Cursor const& cursor) {
        auto* page = page_with_id(id);
        if (!page || !page->window)
            return;
        auto shape = OpenArcX11::Cursor::Arrow;
        cursor.visit(
            [&](Gfx::StandardCursor standard) {
                switch (standard) {
                case Gfx::StandardCursor::Hand:
                    shape = OpenArcX11::Cursor::Hand;
                    break;
                case Gfx::StandardCursor::IBeam:
                    shape = OpenArcX11::Cursor::Text;
                    break;
                case Gfx::StandardCursor::Crosshair:
                case Gfx::StandardCursor::Eyedropper:
                    shape = OpenArcX11::Cursor::Crosshair;
                    break;
                case Gfx::StandardCursor::Move:
                case Gfx::StandardCursor::Drag:
                case Gfx::StandardCursor::OpenHand:
                    shape = OpenArcX11::Cursor::Move;
                    break;
                case Gfx::StandardCursor::Wait:
                case Gfx::StandardCursor::Progress:
                    shape = OpenArcX11::Cursor::Wait;
                    break;
                case Gfx::StandardCursor::ResizeHorizontal:
                case Gfx::StandardCursor::ResizeColumn:
                    shape = OpenArcX11::Cursor::ResizeColumn;
                    break;
                case Gfx::StandardCursor::ResizeVertical:
                case Gfx::StandardCursor::ResizeRow:
                    shape = OpenArcX11::Cursor::ResizeRow;
                    break;
                case Gfx::StandardCursor::Disallowed:
                    shape = OpenArcX11::Cursor::NotAllowed;
                    break;
                case Gfx::StandardCursor::Help:
                    shape = OpenArcX11::Cursor::Help;
                    break;
                case Gfx::StandardCursor::Hidden:
                    shape = OpenArcX11::Cursor::Hidden;
                    break;
                default:
                    break;
                }
            },
            [&](Gfx::ImageCursor const&) {});
        OpenArcX11::set_cursor(page->window, shape);
    };

    // The renderer went away: the shell shows its crash page for the tab.
    auto crashed = move(view.on_web_content_crashed);
    view.on_web_content_crashed = [id, crashed = move(crashed)](auto reason) mutable {
        if (crashed)
            crashed(reason);
        auto* page = page_with_id(id);
        if (!page)
            return;
        JsonObject object = page_object(*page);
        // Chromium's TERMINATION_STATUS_PROCESS_CRASHED.
        object.set("status"sv, 2);
        emit("crashed"sv, move(object));
    };

    // A site's camera, location, microphone and notifications go through the shell's prompt, as on the other engines.
    // The answer holds for the site until quit; Ladybird keeps no decision of its own, so it asks again next time.
    view.on_request_permission = [id](WebView::PermissionPromptRequest const& request, WebView::PermissionPromptCallback on_outcome) {
        auto* page = page_with_id(id);
        auto kind = permission_kind(request.name);
        if (!page || kind.is_empty() || request.kind != WebView::PermissionPromptKind::Question) {
            on_outcome(Web::Permissions::PromptOutcome::Cancelled);
            return;
        }
        auto origin = request.top_level_origin.serialize().to_byte_string();
        auto key = ByteString::formatted("{} {}", kind, origin);
        if (auto decision = s_site_decisions.get(key); decision.has_value()) {
            on_outcome(*decision ? Web::Permissions::PromptOutcome::AllowOnce : Web::Permissions::PromptOutcome::Cancelled);
            return;
        }
        leave_fullscreen_to_ask(*page);
        auto prompt = LADYBIRD_PAGE_TAG | s_next_prompt++;
        s_permission_answers.set(prompt, [key, on_outcome = move(on_outcome)](Web::Permissions::PromptOutcome outcome) mutable {
            on_outcome(outcome);
            (void)key;
        });
        JsonObject object = page_object(*page);
        object.set("prompt"sv, id_value(prompt));
        object.set("origin"sv, text_value(origin));
        object.set("kind"sv, kind);
        object.set("key"sv, text_value(key));
        emit("permission"sv, move(object));
    };

    // A web sign-in ends at the app's callback (`openarc-auth://callback?…`): the shell takes it before Ladybird would
    // look for the scheme's app, also with no click in the page.
    view.on_hand_over_url = [id](URL::URL const& url) -> bool {
        auto* page = page_with_id(id);
        // Share links need the originating page, even when a different window is in front.
        bool const shared_link = url.scheme() == "openarc"sv && url.serialized_host().equals_ignoring_ascii_case("share"sv);
        if (!page || (!shared_link && url.scheme() != "openarc-auth"sv))
            return false;
        JsonObject object = page_object(*page);
        object.set("url"sv, url.serialize());
        emit("hand_over"sv, move(object));
        return true;
    };

    view.on_request_alert = [id](URL::Origin const& origin, Utf16String const& message) {
        if (auto* page = page_with_id(id))
            request_dialog(*page, 0, origin, message, {});
    };
    view.on_request_confirm = [id](URL::Origin const& origin, Utf16String const& message) {
        if (auto* page = page_with_id(id))
            request_dialog(*page, 1, origin, message, {});
    };
    view.on_request_prompt = [id](URL::Origin const& origin, Utf16String const& message, Utf16String const& default_text) {
        if (auto* page = page_with_id(id))
            request_dialog(*page, 2, origin, message, default_text);
    };
    view.on_request_dismiss_dialog = [id] { withdraw_dialogs(id); };
    // The frame that asked is gone: nothing waits for an answer any more.
    view.on_withdraw_dialog = [id] { withdraw_dialogs(id); };

    view.on_request_select_dropdown = [id](Gfx::IntRect select_rect, float, Vector<Web::HTML::SelectItem> items) {
        show_select_menu(id, select_rect, move(items));
    };
    // The page changed the options while the menu is open: the new list replaces it.
    view.on_update_select_dropdown = [id](Gfx::IntRect select_rect, float, Vector<Web::HTML::SelectItem> items) {
        show_select_menu(id, select_rect, move(items));
    };
    view.on_close_select_dropdown = [id] {
        if (auto* page = page_with_id(id))
            ++page->select_request;
    };
    // A file input asks the shell for files.
    view.on_request_file_picker = [id](Web::HTML::FileFilter const&, Web::HTML::AllowMultipleFiles multiple) {
        auto* page = page_with_id(id);
        if (!page)
            return;
        JsonObject object = page_object(*page);
        object.set("multiple"sv, multiple == Web::HTML::AllowMultipleFiles::Yes);
        object.set("request"sv, id_value(++page->file_request));
        emit("file_picker"sv, move(object));
    };
    view.on_withdraw_file_picker = [id] {
        if (auto* page = page_with_id(id))
            ++page->file_request;
    };
    // A colour input asks the shell for a colour, starting from its own.
    view.on_request_color_picker = [id](u64 picker_id, Color current) {
        auto* page = page_with_id(id);
        if (!page)
            return;
        JsonObject object = page_object(*page);
        object.set("color"sv, text_value(current.to_utf16_string_without_alpha().to_byte_string()));
        page->color_request = picker_id;
        object.set("request"sv, id_value(picker_id));
        emit("color_picker"sv, move(object));
    };
    // window.print() prints as File ▸ Print does: the shell prints the whole page as Ladybird draws it.
    view.on_request_print = [id] {
        if (auto* page = page_with_id(id))
            emit("print"sv, page_object(*page));
    };
    // The page's context menu is the shell's: what was under the pointer, as the Chrome engine reports it.
    page.view->on_context_menu = [id](WebView::ContextMenuRequest request) {
        auto* page = page_with_id(id);
        if (!page)
            return;
        auto scale = page->view->device_pixel_ratio();
        JsonObject object = page_object(*page);
        object.set("x"sv, static_cast<i64>(request.widget_position.x() / scale));
        object.set("y"sv, static_cast<i64>(request.widget_position.y() / scale));
        if (request.link_url.has_value())
            object.set("link_url"sv, request.link_url->serialize());
        auto has_selection = request.selected_text.has_value() && !request.selected_text->is_empty();
        object.set("selection_text"sv, has_selection ? *request.selected_text : String {});
        object.set("is_editable"sv, request.is_editable);
        object.set("can_cut"sv, request.is_editable && has_selection);
        object.set("can_copy"sv, has_selection);
        object.set("can_paste"sv, request.is_editable);
        object.set("can_select_all"sv, request.is_editable);
        object.set("can_undo"sv, request.is_editable);
        object.set("can_redo"sv, request.is_editable);
        StringView media_type = "none"sv;
        if (request.kind == WebView::ContextMenuKind::Image) {
            media_type = "image"sv;
            if (request.resource_url.has_value())
                object.set("src_url"sv, request.resource_url->serialize());
            object.set("has_image_contents"sv, request.image_can_be_copied);
        } else if (request.kind == WebView::ContextMenuKind::Media && request.media.has_value()) {
            media_type = request.media->is_video ? "video"sv : "audio"sv;
        }
        object.set("media_type"sv, media_type);
        if (request.misspelled_word.has_value())
            object.set("misspelled_word"sv, request.misspelled_word->to_utf8_but_should_be_ported_to_utf16());
        JsonArray guesses;
        for (auto const& guess : request.spelling_guesses)
            guesses.must_append(guess.to_utf8_but_should_be_ported_to_utf16());
        object.set("dictionary_suggestions"sv, move(guesses));
        object.set("page_url"sv, text_value(display_url(*page)));
        page->context_request = move(request);
        emit("context_menu"sv, move(object));
    };

    // LibWebView skips this callback if the page consumed the event or cancelled its default action.
    view.on_finish_handling_key_event = [id](Web::KeyEvent const& event) {
        auto* page = page_with_id(id);
        if (!page || page->hidden || event.type != Web::KeyEvent::Type::KeyDown || !event.browser_data)
            return;
        auto const& shortcut = as<ShortcutData const>(*event.browser_data);
        JsonObject object = page_object(*page);
        object.set("id"sv, id_value(shortcut.id));
        emit("reserved_key"sv, move(object));
    };

    // A drop the page left alone opens what was dropped, the first in the tab and the rest in new tabs. Text goes into
    // the text field it was dropped on instead, and a link's text too; a link dropped elsewhere opens.
    view.on_finish_handling_drag_event = [id](Web::DragEvent const& event) {
        auto* page = page_with_id(id);
        if (!page || event.type != Web::DragEvent::Type::Drop || !event.browser_data)
            return;
        auto const& data = as<DragData const>(*event.browser_data);
        auto urls = data.urls;
        if (!data.text.is_empty()) {
            drop_text(*page, event.position, data.text, urls.is_empty() ? Optional<URL::URL> {} : urls.first());
            return;
        }
        for (size_t i = 0; i < urls.size(); ++i) {
            if (i == 0)
                page->view->load_from_browser_ui(urls[i]);
            else
                page->view->open_url_in_new_tab(urls[i], Web::HTML::ActivateTab::No);
        }
    };

    // The input method shows its candidates beside the focused text field's caret.
    view.on_input_method_state_change = [id] {
        auto* page = page_with_id(id);
        if (!page || !page->window)
            return;
        auto const& state = page->view->input_method_state();
        if (state.is_enabled && state.caret_rect.has_value()) {
            auto const& caret = *state.caret_rect;
            OpenArcX11::set_text_caret(page->window, true, caret.x().value(), caret.y().value(), caret.width().value(), caret.height().value());
        } else {
            OpenArcX11::set_text_caret(page->window, false, 0, 0, 0, 0);
        }
    };

    view.on_state_change = [id] {
        auto* page = page_with_id(id);
        if (!page)
            return;
        if (page->view->can_navigate_back() != page->reported_back || page->view->can_navigate_forward() != page->reported_forward)
            report_navigation_state(*page);
    };
}

static Page& add_page(u64 id, NonnullOwnPtr<PageView> view, bool is_private)
{
    auto page = adopt_own(*new Page(id, move(view)));
    page->is_private = is_private;
    auto& reference = *page;
    s_pages.set(id, move(page));
    set_up_callbacks(reference);
    return reference;
}

static void attach_window(Page& page, u64 parent)
{
    if (page.window) {
        OpenArcX11::destroy_window(page.window);
        page.window = 0;
    }
    if (!parent || s_offscreen)
        return;
    page.window = OpenArcX11::create_window(parent, page.size.width(), page.size.height());
    if (!page.hidden)
        OpenArcX11::set_visible(page.window, true);
}

static void set_hidden(Page& page, bool hidden)
{
    page.hidden = hidden;
    page.pressed_buttons = 0;
    if (page.window)
        OpenArcX11::set_visible(page.window, !hidden);
    page.view->set_system_visibility_state(hidden ? Web::HTML::VisibilityState::Hidden : Web::HTML::VisibilityState::Visible);
    if (!hidden)
        paint_page(page);
}

static void close_page(Page& page)
{
    if (page.closed)
        return;
    page.closed = true;
    for (auto& input : page.console_queue)
        answer_console(input.request, {});
    page.console_queue.clear();
    if (s_last_focused_page == page.id)
        s_last_focused_page = 0;
    // Closing skips beforeunload: the shell already asked.
    if (auto close = page.view->prepare_for_close_without_prompting())
        close();
    if (page.window)
        OpenArcX11::destroy_window(page.window);
    page.window = 0;
    auto id = page.id;
    // The view goes after this turn: Ladybird may still be inside one of its callbacks.
    Core::deferred_invoke([id] { s_pages.remove(id); });
}

// MARK: - Loading

static void load(Page& page, ByteString const& url_text)
{
    page.scheme_url.clear();
    if (auto url = WebView::sanitize_url(MUST(String::from_byte_string(url_text))); url.has_value()) {
        page.view->load_from_browser_ui(*url);
        return;
    }
    if (auto url = URL::Parser::basic_parse(url_text); url.has_value())
        page.view->load_from_browser_ui(*url);
}

// MARK: - Input from the page's window

static Web::UIEvents::KeyModifier modifiers_from_state(unsigned state)
{
    unsigned modifiers = Web::UIEvents::KeyModifier::Mod_None;
    if (state & OpenArcX11::ShiftMask)
        modifiers |= Web::UIEvents::KeyModifier::Mod_Shift;
    if (state & OpenArcX11::ControlMask)
        modifiers |= Web::UIEvents::KeyModifier::Mod_Ctrl;
    if (state & OpenArcX11::AltMask)
        modifiers |= Web::UIEvents::KeyModifier::Mod_Alt;
    if (state & OpenArcX11::SuperMask)
        modifiers |= Web::UIEvents::KeyModifier::Mod_Super;
    return static_cast<Web::UIEvents::KeyModifier>(modifiers);
}

static Web::UIEvents::MouseButton buttons_from_state(unsigned state)
{
    unsigned buttons = 0;
    if (state & OpenArcX11::Button1Mask)
        buttons |= to_underlying(Web::UIEvents::MouseButton::Primary);
    if (state & OpenArcX11::Button2Mask)
        buttons |= to_underlying(Web::UIEvents::MouseButton::Middle);
    if (state & OpenArcX11::Button3Mask)
        buttons |= to_underlying(Web::UIEvents::MouseButton::Secondary);
    return static_cast<Web::UIEvents::MouseButton>(buttons);
}

static Web::UIEvents::MouseButton button_from_number(int button)
{
    switch (button) {
    case 1:
        return Web::UIEvents::MouseButton::Primary;
    case 2:
        return Web::UIEvents::MouseButton::Middle;
    case 3:
        return Web::UIEvents::MouseButton::Secondary;
    case 8:
        return Web::UIEvents::MouseButton::Backward;
    case 9:
        return Web::UIEvents::MouseButton::Forward;
    default:
        return Web::UIEvents::MouseButton::None;
    }
}

static void focus_page(Page& page)
{
    if (page.window)
        OpenArcX11::focus(page.window);
    if (s_last_focused_page != page.id) {
        s_last_focused_page = page.id;
        emit("focused"sv, page_object(page));
    }
}

static Web::MouseEvent mouse_event(Web::MouseEvent::Type type, int x, int y, int root_x, int root_y, unsigned state, Web::UIEvents::MouseButton button, int click_count)
{
    Web::MouseEvent event {};
    event.type = type;
    event.position = { x, y };
    event.screen_position = { root_x, root_y };
    event.button = button;
    event.buttons = buttons_from_state(state);
    if (type == Web::MouseEvent::Type::MouseDown)
        event.buttons = static_cast<Web::UIEvents::MouseButton>(to_underlying(event.buttons) | to_underlying(button));
    event.modifiers = modifiers_from_state(state);
    event.click_count = click_count;
    return event;
}

static Web::DragEvent drag_event(OpenArcX11::Event const& event)
{
    using Type = OpenArcX11::Event::Type;
    auto type = event.type == Type::DragEnter ? Web::DragEvent::Type::DragStart
        : event.type == Type::DragMove        ? Web::DragEvent::Type::DragMove
        : event.type == Type::DragLeave       ? Web::DragEvent::Type::DragEnd
                                              : Web::DragEvent::Type::Drop;
    Vector<Web::HTML::SelectedFile> files;
    OwnPtr<Web::BrowserInputData> browser_data;
    Vector<URL::URL> urls;
    for (auto const& uri : event.uris) {
        auto url = URL::Parser::basic_parse(StringView { uri.data(), uri.size() });
        if (!url.has_value())
            continue;
        if (type == Web::DragEvent::Type::DragStart && url->scheme() == "file"sv) {
            auto path = URL::percent_decode(url->serialize_path());
            if (auto file = WebView::create_selected_file(path); !file.is_error())
                files.append(file.release_value());
        }
        urls.append(url.release_value());
    }
    if (type == Web::DragEvent::Type::Drop)
        browser_data = make<DragData>(move(urls), String::from_utf8_with_replacement_character(StringView { event.text.data(), event.text.size() }));
    auto button = Web::UIEvents::MouseButton::Primary;
    return { type, { event.x, event.y }, { event.root_x, event.root_y }, button, button, modifiers_from_state(event.state), move(files), move(browser_data) };
}

static void handle_window_event(OpenArcX11::Event const& event)
{
    auto* page = s_offscreen ? page_with_id(event.window) : page_with_window(event.window);
    if (!page)
        return;
    using Type = OpenArcX11::Event::Type;
    switch (event.type) {
    case Type::Exposed:
        paint_page(*page);
        if (page->fullscreen && page->wants_focus && !OpenArcX11::has_focus(page->window))
            OpenArcX11::focus(page->window);
        break;
    case Type::MouseMove:
        page->view->enqueue_input_event(mouse_event(Web::MouseEvent::Type::MouseMove, event.x, event.y, event.root_x, event.root_y, event.state, Web::UIEvents::MouseButton::None, 0));
        break;
    case Type::MouseDown:
        focus_page(*page);
        page->view->enqueue_input_event(mouse_event(Web::MouseEvent::Type::MouseDown, event.x, event.y, event.root_x, event.root_y, event.state, button_from_number(event.button), event.click_count));
        break;
    case Type::MouseUp:
        page->view->enqueue_input_event(mouse_event(Web::MouseEvent::Type::MouseUp, event.x, event.y, event.root_x, event.root_y, event.state, button_from_number(event.button), event.click_count));
        break;
    case Type::Wheel: {
        auto mouse = mouse_event(Web::MouseEvent::Type::MouseWheel, event.x, event.y, event.root_x, event.root_y, event.state, Web::UIEvents::MouseButton::None, 0);
        if (event.wheel_pixels_x != 0 || event.wheel_pixels_y != 0) {
            // Windows' distances: a wheel's steps (each 120ths of a notch) or a touchpad's continuous scrolling.
            mouse.wheel_delta_x = event.wheel_pixels_x;
            mouse.wheel_delta_y = event.wheel_pixels_y;
            mouse.wheel_delta_precision = event.wheel_precise ? Web::WheelDeltaPrecision::Precise : Web::WheelDeltaPrecision::Discrete;
            if (event.wheel_precise) {
                mouse.wheel_tick_120ths_x = Web::wheel_tick_120ths_from_pixel_delta(mouse.wheel_delta_x, mouse.wheel_delta_precision);
                mouse.wheel_tick_120ths_y = Web::wheel_tick_120ths_from_pixel_delta(mouse.wheel_delta_y, mouse.wheel_delta_precision);
            } else {
                mouse.wheel_tick_120ths_x = event.wheel_ticks_x;
                mouse.wheel_tick_120ths_y = event.wheel_ticks_y;
            }
        } else {
            // One notch scrolls three lines of 40 pixels, as the Qt UI's discrete wheel does.
            static constexpr double notch = 120;
            mouse.wheel_delta_x = event.wheel_x * notch;
            mouse.wheel_delta_y = event.wheel_y * notch;
            mouse.wheel_delta_precision = Web::WheelDeltaPrecision::Discrete;
            mouse.wheel_tick_120ths_x = Web::wheel_tick_120ths_from_pixel_delta(mouse.wheel_delta_x, mouse.wheel_delta_precision);
            mouse.wheel_tick_120ths_y = Web::wheel_tick_120ths_from_pixel_delta(mouse.wheel_delta_y, mouse.wheel_delta_precision);
        }
        page->view->enqueue_input_event(move(mouse));
        break;
    }
    case Type::Leave: {
        Web::MouseEvent leave {};
        leave.type = Web::MouseEvent::Type::MouseLeave;
        page->view->enqueue_input_event(move(leave));
        break;
    }
    case Type::KeyDown:
    case Type::KeyUp: {
        auto down = event.type == Type::KeyDown;
        OwnPtr<Web::BrowserInputData> shortcut;
        if (down && !(event.state & OpenArcX11::LayoutModifiers)) {
            auto name = key_name_for_keysym(event.base_keysym);
            auto modifiers = shell_modifiers(event.state);
            // Escape leaves element fullscreen before the page or the shell's shortcuts see it.
            if (page->fullscreen && name == "escape"sv && modifiers == 0) {
                page->view->exit_fullscreen();
                return;
            }
            // The shell's shortcuts are kept from the page.
            for (auto const& reserved : s_reserved_keys) {
                if (!name.is_empty() && reserved.key == name && reserved.modifiers == modifiers) {
                    JsonObject object = page_object(*page);
                    object.set("id"sv, id_value(reserved.id));
                    emit("reserved_key"sv, move(object));
                    return;
                }
            }
            for (auto const& key : s_unhandled_keys) {
                if (!name.is_empty() && key.key == name && key.modifiers == modifiers) {
                    shortcut = make<ShortcutData>(key.id);
                    break;
                }
            }
        }
        auto code_point = event.code_point;
        if (down && !event.text.empty() && !(event.state & (OpenArcX11::ControlMask | OpenArcX11::SuperMask))) {
            Vector<u32> typed;
            for (auto typed_code_point : Utf8View { StringView { event.text.data(), event.text.size() } })
                typed.append(typed_code_point);
            // A composition the input method committed, or text it made of a key, goes in as typed characters.
            if (event.keysym == 0 || typed.size() > 1) {
                for (auto typed_code_point : typed) {
                    page->view->enqueue_input_event(key_event(true, 0, 0, 0, 0, typed_code_point, false));
                    page->view->enqueue_input_event(key_event(false, 0, 0, 0, 0, typed_code_point, false));
                }
                break;
            }
            if (typed.size() == 1)
                code_point = typed[0];
        }
        auto key = key_event(down, event.keysym, event.base_keysym, event.keycode, event.state, code_point, event.repeat);
        key.browser_data = move(shortcut);
        page->view->enqueue_input_event(move(key));
        break;
    }
    case Type::DragEnter:
    case Type::DragMove:
    case Type::DragLeave:
    case Type::Drop:
        page->view->enqueue_input_event(drag_event(event));
        break;
    case Type::InputMethod:
        // As Ladybird's Qt UI takes an input method's event: what it committed, then what it is still composing, shown
        // in the page as marked text.
        if (!event.text.empty())
            page->view->commit_text_from_input_method(Utf16String::from_utf8_with_replacement_character(StringView { event.text.data(), event.text.size() }));
        page->view->set_marked_text_from_input_method(Utf16String::from_utf8_with_replacement_character(StringView { event.preedit.data(), event.preedit.size() }));
        break;
    case Type::Resized:
        if (event.width > 0 && event.height > 0 && page->size != Gfx::IntSize { event.width, event.height }) {
            page->size = { event.width, event.height };
            page->view->set_viewport(page->size);
            paint_page(*page);
        }
        break;
    case Type::Focused:
        for (auto& entry : s_pages)
            entry.value->wants_focus = entry.value.ptr() == page;
        page->view->set_has_system_focus(true);
        if (s_last_focused_page != page->id) {
            s_last_focused_page = page->id;
            emit("focused"sv, page_object(*page));
        }
        break;
    case Type::Unfocused:
        page->view->set_has_system_focus(false);
        break;
    }
}

#ifndef AK_OS_WINDOWS
// The shell has already converted local coordinates and scroll distances to device pixels.
static void offscreen_input(Page& page, JsonObject const& command)
{
    if (page.hidden)
        return;
    using Type = OpenArcX11::Event::Type;
    static constexpr Type types[] = { Type::MouseMove, Type::MouseDown, Type::MouseUp, Type::Leave, Type::Wheel, Type::KeyDown, Type::KeyUp, Type::InputMethod };
    auto kind = get_id(command, "kind"sv);
    if (kind >= sizeof(types) / sizeof(types[0]))
        return;
    OpenArcX11::Event event;
    event.type = types[kind];
    event.window = page.id;
    event.x = event.root_x = static_cast<int>(get_number(command, "x"sv));
    event.y = event.root_y = static_cast<int>(get_number(command, "y"sv));
    event.button = static_cast<int>(get_id(command, "button"sv));
    event.click_count = static_cast<int>(get_id(command, "clicks"sv));
    event.wheel_pixels_x = -get_number(command, "dx"sv);
    event.wheel_pixels_y = -get_number(command, "dy"sv);
    event.wheel_precise = true;
    auto modifiers = get_id(command, "mods"sv);
    if (modifiers & 1)
        event.state |= OpenArcX11::ShiftMask;
    if (modifiers & 2)
        event.state |= OpenArcX11::ControlMask;
    if (modifiers & 4)
        event.state |= OpenArcX11::AltMask;
    if (modifiers & 8)
        event.state |= OpenArcX11::SuperMask;
    if (event.button >= 1 && event.button <= 3) {
        auto mask = OpenArcX11::Button1Mask << (event.button - 1);
        if (event.type == Type::MouseDown) {
            page.pressed_buttons |= mask;
            page.view->set_has_system_focus(true);
        } else if (event.type == Type::MouseUp) {
            page.pressed_buttons &= ~mask;
        }
    }
    if (event.type == Type::Leave)
        page.pressed_buttons = 0;
    event.state |= page.pressed_buttons;
    if (event.type == Type::KeyDown || event.type == Type::KeyUp || event.type == Type::InputMethod) {
        auto text = get_text(command, "text"sv);
        event.text.assign(text.characters(), text.length());
        event.base_keysym = keysym_for_virtual_key(static_cast<unsigned>(get_id(command, "key"sv)));
        event.keysym = event.base_keysym;
        if (!text.is_empty() && static_cast<unsigned char>(text[0]) >= 32)
            event.keysym = keysym_for_dom_code({}, text.view());
    }
    // A committed string follows earlier keys in the same queue. The input method's
    // direct commit call would overtake keyboard events still in flight.
    if (event.type == Type::InputMethod) {
        event.type = Type::KeyDown;
        event.keysym = 0;
    }
    handle_window_event(event);
}
#endif

// MARK: - The agent's input

// DevTools' input methods (Input.dispatchMouseEvent, Input.dispatchKeyEvent, Input.insertText) for a page, as the Mac
// app's Ladybird pages take them: as events of the page's own window, so the page takes them as the person's own, user
// activation included. Points are CSS pixels of the viewport.
static void agent_input(Page& page, JsonObject const& command)
{
    auto method = get_text(command, "method"sv);
    auto params = command.get_object("params"sv).value_or(JsonObject {});
    auto modifier_bits = static_cast<unsigned>(get_number(params, "modifiers"sv));
    unsigned state = 0;
    if (modifier_bits & 1)
        state |= OpenArcX11::AltMask;
    if (modifier_bits & 2)
        state |= OpenArcX11::ControlMask;
    if (modifier_bits & 4)
        state |= OpenArcX11::SuperMask;
    if (modifier_bits & 8)
        state |= OpenArcX11::ShiftMask;
    if (method == "Input.insertText"sv) {
        focus_page(page);
        auto text = get_text(params, "text"sv);
        for (auto code_point : Utf8View { text.view() }) {
            auto down = key_event(true, 0, 0, 0, 0, code_point, false);
            page.view->enqueue_input_event(move(down));
            page.view->enqueue_input_event(key_event(false, 0, 0, 0, 0, code_point, false));
        }
        return;
    }
    if (method == "Input.dispatchKeyEvent"sv) {
        auto type = get_text(params, "type"sv);
        auto text = get_text(params, "text"sv);
        if (type == "char"sv) {
            for (auto code_point : Utf8View { text.view() })
                page.view->enqueue_input_event(key_event(true, 0, 0, 0, 0, code_point, false));
            return;
        }
        auto code = get_text(params, "code"sv);
        auto key = get_text(params, "key"sv);
        auto keysym = keysym_for_dom_code(code, key);
        u32 code_point = 0;
        if (!text.is_empty())
            code_point = *Utf8View { text.view() }.begin();
        else if (Utf8View { key.view() }.length() == 1)
            code_point = *Utf8View { key.view() }.begin();
        focus_page(page);
        page.view->enqueue_input_event(key_event(type != "keyUp"sv, keysym, keysym, 0, state, code_point, false));
        return;
    }
    if (method == "Input.dispatchMouseEvent"sv) {
        auto type = get_text(params, "type"sv);
        auto scale = page.view->device_pixel_ratio() * page.view->zoom_level();
        auto x = static_cast<int>(get_number(params, "x"sv) * scale);
        auto y = static_cast<int>(get_number(params, "y"sv) * scale);
        auto button_name = get_text(params, "button"sv);
        auto button = button_name == "right"sv ? 3 : button_name == "middle"sv ? 2 : 1;
        auto clicks = static_cast<int>(get_number(params, "clickCount"sv, 1));
        if (type == "mouseWheel"sv) {
            auto mouse = mouse_event(Web::MouseEvent::Type::MouseWheel, x, y, x, y, state, Web::UIEvents::MouseButton::None, 0);
            mouse.wheel_delta_x = get_number(params, "deltaX"sv) * scale;
            mouse.wheel_delta_y = get_number(params, "deltaY"sv) * scale;
            mouse.wheel_delta_precision = Web::WheelDeltaPrecision::Precise;
            mouse.wheel_tick_120ths_x = Web::wheel_tick_120ths_from_pixel_delta(mouse.wheel_delta_x, mouse.wheel_delta_precision);
            mouse.wheel_tick_120ths_y = Web::wheel_tick_120ths_from_pixel_delta(mouse.wheel_delta_y, mouse.wheel_delta_precision);
            page.view->enqueue_input_event(move(mouse));
        } else if (type == "mouseMoved"sv) {
            page.view->enqueue_input_event(mouse_event(Web::MouseEvent::Type::MouseMove, x, y, x, y, state, Web::UIEvents::MouseButton::None, 0));
        } else if (type == "mousePressed"sv) {
            focus_page(page);
            page.view->enqueue_input_event(mouse_event(Web::MouseEvent::Type::MouseDown, x, y, x, y, state, button_from_number(button), clicks));
        } else if (type == "mouseReleased"sv) {
            page.view->enqueue_input_event(mouse_event(Web::MouseEvent::Type::MouseUp, x, y, x, y, state, button_from_number(button), clicks));
        }
    }
}

// MARK: - Downloads

static int download_state(WebView::FileDownloader::DownloadStatus status)
{
    switch (status) {
    case WebView::FileDownloader::DownloadStatus::InProgress:
    case WebView::FileDownloader::DownloadStatus::Paused:
        return 0;
    case WebView::FileDownloader::DownloadStatus::Completed:
        return 1;
    case WebView::FileDownloader::DownloadStatus::Canceled:
        return 2;
    case WebView::FileDownloader::DownloadStatus::Failed:
        return 3;
    }
    return 0;
}

class DownloadsObserver final : public WebView::FileDownloaderObserver {
public:
    AK_ALLOC_WITH_KMALLOC;

    static RefPtr<WebView::FileDownloader::DownloadOwner> owner_for_view(WebView::ViewImplementation const* view)
    {
        auto owner = make_ref_counted<WebView::FileDownloader::DownloadOwner>();
        auto* page = view ? page_with_view(*view) : nullptr;
        if (!page) {
            owner->destination = [](ByteString const&) -> ErrorOr<LexicalPath> { return Error::from_errno(ECANCELED); };
            return owner;
        }

        owner->destination = [](ByteString const& file) {
            return WebView::Application::the().default_path_for_downloaded_file(file);
        };
        // A transfer can outlive the view. Never retain a page pointer or ask which page has focus later.
        owner->report = [id = page->id, is_private = page->is_private](WebView::FileDownloader::Download const& download) {
            if (is_private == (download.is_private == WebView::IsPrivate::Yes))
                send_update(download, id, is_private);
        };
        return owner;
    }

    virtual void download_added(WebView::FileDownloader::Download const& download) override { report(download); }
    virtual void download_updated(WebView::FileDownloader::Download const& download) override { report(download); }

private:
    static void report(WebView::FileDownloader::Download const& download)
    {
        if (download.owner && download.owner->report)
            download.owner->report(download);
    }

    static void send_update(WebView::FileDownloader::Download const& download, u64 page, bool is_private)
    {
        JsonObject object;
        object.set("page"sv, id_value(page));
        object.set("private"sv, is_private);
        object.set("id"sv, id_value(download.id));
        object.set("name"sv, download.destination.basename());
        object.set("url"sv, download.url.serialize());
        object.set("path"sv, text_value(download.destination.string()));
        object.set("received"sv, static_cast<double>(download.downloaded_size));
        object.set("total"sv, static_cast<double>(download.total_size.value_or(0)));
        object.set("speed"sv, static_cast<double>(download.bytes_per_second.value_or(0)));
        object.set("state"sv, download_state(download.status));
        emit("download"sv, move(object));
    }
};

// MARK: - Notifications and the clipboard

// A site's notifications show as the shell's system notifications.
class HostNotifications;
static HostNotifications* s_notifications = nullptr;

class HostNotifications final : public WebView::NotificationBackend {
public:
    AK_ALLOC_WITH_KMALLOC;

    HostNotifications() { s_notifications = this; }
    virtual ~HostNotifications() override
    {
        if (s_notifications == this)
            s_notifications = nullptr;
    }

    virtual void show(WebView::PlatformNotification const& notification) override
    {
        JsonObject object;
        object.set("id"sv, id_value(notification.id));
        if (notification.replaces.has_value())
            object.set("replaces"sv, id_value(*notification.replaces));
        object.set("title"sv, notification.data.title.to_utf8_but_should_be_ported_to_utf16());
        object.set("body"sv, notification.data.body.to_utf8_but_should_be_ported_to_utf16());
        object.set("site"sv, notification.attribution);
        emit("notification"sv, move(object));
        if (on_shown)
            on_shown(notification.id);
    }

    virtual void close(u64 id) override
    {
        JsonObject object;
        object.set("id"sv, id_value(id));
        emit("notification_closed"sv, move(object));
        if (on_closed)
            on_closed(id, ByUser::No);
    }
};

static HashMap<u64, Function<void(ByteString const&)>> s_clipboard_reads;
static u64 s_next_clipboard_read = 1;

// MARK: - The application

class Application final : public WebView::Application {
    WEB_VIEW_APPLICATION(Application)

public:
    AK_ALLOC_WITH_KMALLOC;

private:
    explicit Application(Optional<ByteString> binary_path)
        : WebView::Application(move(binary_path))
    {
    }

    // The shell runs one host per runtime with its own data folder; it neither hands URLs to another Ladybird process
    // nor takes them from one.
    virtual bool should_coordinate_browser_process() const override { return false; }
    virtual bool supports_private_browsing_windows() const override { return true; }

    // Ladybird deletes the previous run's session cookies as it opens its database unless its own "restore previous
    // session" setting is on. OpenArc brings its tabs back at launch, so their sign-ins must come back too. This is
    // the only hook between the settings being read and the database being opened.
    virtual Core::EventLoop& create_platform_event_loop() override
    {
        if (!settings().restore_previous_session())
            settings().apply_changes(R"({"restorePreviousSession":true})"sv);
        return WebView::Application::create_platform_event_loop();
    }

    virtual Optional<WebView::ViewImplementation&> active_web_view() const override
    {
        if (auto* page = page_with_id(s_last_focused_page))
            return *page->view;
        return {};
    }

    virtual void open_url_in_new_tab(URL::URL const& url, Web::HTML::ActivateTab activate_tab, WebView::ViewImplementation const* source_view = nullptr) const override
    {
        auto* page = source_view ? page_with_view(*source_view) : page_with_id(s_last_focused_page);
        JsonObject object;
        object.set("opener"sv, id_value(page ? page->id : 0));
        object.set("url"sv, url.serialize());
        object.set("background"sv, activate_tab == Web::HTML::ActivateTab::No);
        emit("open"sv, move(object));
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

    // OpenArc's own addresses a page links to open in the page's tab through the shell, which serves them.
    virtual void resolve_external_url_handler(URL::URL const& url, WebView::ExternalURLHandlerCallback callback) const override
    {
        if (url.scheme() == "openarc"sv || url.scheme() == "chrome"sv) {
            if (auto* page = page_with_id(s_last_focused_page)) {
                JsonObject object = page_object(*page);
                object.set("url"sv, url.serialize());
                emit("internal_url"sv, move(object));
            }
        }
        callback(nullptr);
    }

    // Downloads go to the folder chosen in Settings without asking (the Downloads folder until the shell names one,
    // or when it is gone), under a name no file there has yet. A page capture goes to a temporary file read back.
    virtual ErrorOr<ByteString> default_download_directory() const override
    {
        auto directory = download_directory();
        if (!FileSystem::is_directory(directory))
            return Error::from_errno(ENOENT);
        return directory;
    }

    virtual NonnullRefPtr<Core::Promise<ByteString>> ask_user_for_download_path(ByteString const& suggestion) const override
    {
        // Ladybird suggests a free path in the downloads directory, or only a file name; the name is what counts here.
        auto file = LexicalPath::basename(suggestion);
        ByteString directory;
        if (s_screenshot_captures > 0 && file.starts_with("screenshot-"sv) && file.ends_with(".png"sv))
            directory = Core::StandardPaths::tempfile_directory();
        else
            directory = download_directory();
        if (!FileSystem::is_directory(directory))
            return Core::Promise<ByteString>::rejected(Error::from_errno(ENOENT));
        return Core::Promise<ByteString>::resolved(unused_path(directory, file));
    }

    static ByteString download_directory()
    {
        if (!s_download_directory.is_empty() && FileSystem::is_directory(s_download_directory))
            return s_download_directory;
        return Core::StandardPaths::downloads_directory();
    }

    static ByteString unused_path(ByteString const& directory, ByteString const& file)
    {
        return WebView::Application::the().file_downloader().free_destination(directory, file).string();
    }

    // The shell's downloads list shows a finished download; no dialog.
    virtual void display_download_confirmation_dialog(StringView, LexicalPath const&) const override { }

    virtual void display_error_dialog(StringView error_message) const override
    {
        warnln("openarc-ladybird: {}", error_message);
    }

    // A paste reads the shell's clipboard, which the shell answers asynchronously.
    virtual void read_clipboard_item(Function<void(Web::Clipboard::SystemClipboardItem)> on_read) const override
    {
        auto id = request_clipboard();
        s_clipboard_reads.set(id, [on_read = move(on_read)](ByteString const& text) mutable {
            Web::Clipboard::SystemClipboardItem item;
            if (!text.is_empty())
                item.system_clipboard_representations.empend("text/plain"_string, text);
            on_read(move(item));
        });
    }

    virtual void read_clipboard_text(ClipboardType, Function<void(Utf16String)> on_read) const override
    {
        auto id = request_clipboard();
        s_clipboard_reads.set(id, [on_read = move(on_read)](ByteString const& text) mutable {
            on_read(Utf16String::from_utf8(MUST(String::from_byte_string(text))));
        });
    }

    static u64 request_clipboard()
    {
        auto id = s_next_clipboard_read++;
        JsonObject object;
        object.set("id"sv, id_value(id));
        emit("read_clipboard"sv, move(object));
        return id;
    }

    virtual NonnullOwnPtr<WebView::NotificationBackend> create_notification_backend() override
    {
        return make<HostNotifications>();
    }

    // The clipboard is the shell's: text a page copies goes there, and a paste reads what the shell last sent.
    virtual void insert_clipboard_item(Web::Clipboard::SystemClipboardItem item) override
    {
        WebView::Application::insert_clipboard_item(item);
        // Copy Image decodes the original frame on demand and sends its PNG through the clipboard.
        for (auto const& entry : item.system_clipboard_representations) {
            if (entry.name != "image/png"sv)
                continue;
            if (auto const* data = entry.data.get_pointer<ByteString>()) {
                auto png = encode_base64(data->bytes());
                if (!png.is_error()) {
                    JsonObject object;
                    object.set("png"sv, png.release_value());
                    emit("clipboard_image"sv, move(object));
                    return;
                }
            }
        }
        for (auto const& entry : item.system_clipboard_representations) {
            if (entry.name != "text/plain"sv)
                continue;
            if (auto const* data = entry.data.get_pointer<ByteString>()) {
                JsonObject object;
                object.set("text"sv, text_value(*data));
                emit("clipboard"sv, move(object));
            }
        }
    }
};

// MARK: - The built-in blocker

// OpenArc's lists go into Ladybird's own built-in ones of the same lists, so Ladybird's settings page shows them on.
static constexpr Array<Array<StringView, 2>, 3> s_content_blocker_lists { {
    { "ads"sv, "easyList"sv },
    { "trackers"sv, "easyPrivacy"sv },
    { "cookieBanners"sv, "easyListCookie"sv },
} };

static void set_content_blocker(JsonObject const& command)
{
    auto lists = command.get_object("lists"sv).value_or(JsonObject {});
    auto& settings = WebView::Application::settings();
    auto directory = LexicalPath::join(WebView::Application::profile().paths().data, "ContentBlocking/Lists"sv).string();
    (void)Core::Directory::create(directory, Core::Directory::CreateDirectories::Yes);
    JsonObject built_in_lists;
    JsonObject rewritten_lists;
    for (auto const& entry : s_content_blocker_lists) {
        auto identifier = entry[1];
        auto text = lists.get_string(entry[0]);
        bool rewritten = false;
        if (text.has_value()) {
            auto path = LexicalPath::join(directory, ByteString::formatted("{}.txt", identifier)).string();
            auto bytes = text->bytes();
            bool same = false;
            if (auto existing = Core::File::open(path, Core::File::OpenMode::Read); !existing.is_error()) {
                if (auto contents = existing.value()->read_until_eof(); !contents.is_error())
                    same = contents.value().bytes() == bytes;
            }
            if (!same) {
                if (auto file = Core::File::open(path, Core::File::OpenMode::Write | Core::File::OpenMode::Truncate); !file.is_error()) {
                    (void)file.value()->write_until_depleted(bytes);
                    rewritten = true;
                }
            }
        }
        auto list = settings.content_blocker_list(identifier);
        if (!list.has_value())
            continue;
        built_in_lists.set(identifier, text.has_value());
        // A list in use whose text changed: Ladybird reads lists again only when its settings change.
        if (list->enabled && text.has_value() && rewritten)
            rewritten_lists.set(identifier, false);
    }
    JsonArray disabled_sites;
    if (auto sites = command.get_array("sites"sv); sites.has_value()) {
        sites->for_each([&](JsonValue const& site) {
            if (site.is_string())
                disabled_sites.must_append(site);
        });
    }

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
    blockers.set("enabled"sv, lists.size() > 0);
    blockers.set("disabledSites"sv, move(disabled_sites));
    blockers.set("builtInLists"sv, move(built_in_lists));
    apply(move(blockers));
}

// MARK: - Commands from the shell

static void take_screenshot(Page& page, u64 request, bool full, Gfx::FloatRect fraction, double pixel_width)
{
    auto answer = [request](Optional<String> png) {
        JsonObject object;
        object.set("id"sv, id_value(request));
        if (png.has_value())
            object.set("png"sv, *png);
        else
            object.set("png"sv, JsonValue {});
        emit("picture"sv, move(object));
    };
    if (!full) {
        auto picture = frame_picture(page, fraction, pixel_width);
        answer(picture ? png_base64(*picture) : Optional<String> {});
        return;
    }
    // WebContent paints the whole document into a file read back here.
    ++s_screenshot_captures;
    auto promise = page.view->take_screenshot(WebView::ViewImplementation::ScreenshotType::Full);
    promise->when_resolved([answer](LexicalPath const& path) {
        if (s_screenshot_captures > 0)
            --s_screenshot_captures;
        Optional<String> png;
        if (auto file = Core::File::open(path.string(), Core::File::OpenMode::Read); !file.is_error()) {
            if (auto contents = file.value()->read_until_eof(); !contents.is_error()) {
                if (auto text = encode_base64(contents.value().bytes()); !text.is_error())
                    png = text.release_value();
            }
        }
        (void)FileSystem::remove(path.string(), FileSystem::RecursionMode::Disallowed);
        answer(move(png));
    });
    promise->when_rejected([answer](Error const& error) {
        if (s_screenshot_captures > 0)
            --s_screenshot_captures;
        warnln("openarc-ladybird: the page's screenshot failed: {}", error);
        answer({});
    });
}

// Ladybird's DevTools speak Firefox's protocol: its server starts, and Firefox opens on the page where it is installed;
// otherwise the shell says where to connect from Firefox's about:debugging, as the Mac app does.
static void show_devtools()
{
    auto& application = WebView::Application::the();
    auto message = [](String const& text) {
        JsonObject object;
        object.set("title"sv, "Developer Tools"sv);
        object.set("text"sv, text);
        emit("message"sv, move(object));
    };
    if (!application.devtools_enabled()) {
        if (auto result = application.toggle_devtools_enabled(); result.is_error()) {
            message(MUST(String::formatted("{}", result.error())));
            return;
        }
    }
    if (auto result = application.launch_devtools_client(); result.is_error()) {
        auto port = application.bound_devtools_port().value_or(WebView::default_devtools_port);
        message(MUST(String::formatted("Ladybird's DevTools server listens on localhost:{} ({}). Open about:debugging in Firefox, add localhost:{} as a network location, and inspect this page there.", port, result.error(), port)));
    }
}

// What the shell's context menu chose (page_menu.rs's commands).
static void context_command(Page& page, ByteString const& command)
{
    auto& view = *page.view;
    if (command == "copy"sv) {
        view.copy_selection();
    } else if (command == "cut"sv) {
        view.cut_selection();
    } else if (command == "paste"sv) {
        view.paste_from_clipboard(Web::Clipboard::PasteMode::AllMimeTypes);
    } else if (command == "paste_plain"sv) {
        view.paste_from_clipboard(Web::Clipboard::PasteMode::PlainTextOnly);
    } else if (command == "select_all"sv) {
        view.select_all();
    } else if (command == "undo"sv || command == "redo"sv) {
        unsigned state = OpenArcX11::ControlMask | (command == "redo"sv ? OpenArcX11::ShiftMask : 0);
        view.enqueue_input_event(key_event(true, 'z', 'z', 0, state, 'z', false));
        view.enqueue_input_event(key_event(false, 'z', 'z', 0, state, 'z', false));
    } else if (command == "save_link"sv || command == "save_image"sv) {
        if (page.context_request.has_value()) {
            auto target = command == "save_link"sv ? WebView::ContextMenuNavigationTarget::Link : WebView::ContextMenuNavigationTarget::Resource;
            view.do_context_menu_navigation_action(page.context_request->id, target, WebView::ContextMenuNavigationAction::Download);
        }
    } else if (command == "copy_image"sv) {
        if (page.context_request.has_value() && page.context_request->image_can_be_copied)
            view.copy_context_menu_image();
    } else if (command == "inspect"sv) {
        show_devtools();
        if (WebView::Application::the().devtools_enabled())
            view.inspect_context_menu_element();
    }
}

static void handle_command(JsonObject const& command)
{
    auto name = get_text(command, "c"sv);
    auto page_id = get_id(command, "page"sv);

    if (name == "create"sv) {
        if (page_with_id(page_id))
            return;
        auto is_private = get_flag(command, "private"sv);
        auto view = PageView::create(is_private ? WebView::IsPrivate::Yes : WebView::IsPrivate::No);
        auto& page = add_page(page_id, move(view), is_private);
        page.size = { max(1, static_cast<int>(get_number(command, "w"sv, 800))), max(1, static_cast<int>(get_number(command, "h"sv, 600))) };
        page.view->initialize();
        page.view->set_viewport(page.size);
        page.hidden = get_flag(command, "hidden"sv);
        attach_window(page, get_id(command, "parent"sv));
        set_hidden(page, page.hidden);
        if (auto html = command.get_string("html"sv); html.has_value()) {
            page.scheme_url = MUST(String::from_byte_string(get_text(command, "url"sv)));
            page.view->load_html(*html);
            report_address(page);
        } else if (auto url = get_text(command, "url"sv); !url.is_empty()) {
            load(page, url);
        }
        return;
    }
    if (name == "quit"sv) {
        WebView::Application::the().file_downloader().pause_active_downloads();
        Core::EventLoop::current().quit(0);
        return;
    }
    if (name == "download_dir"sv) {
        s_download_directory = get_text(command, "path"sv);
        return;
    }
    if (name == "cancel_download"sv) {
        WebView::Application::the().file_downloader().cancel_download(get_id(command, "id"sv));
        return;
    }
    if (name == "blocker"sv) {
        set_content_blocker(command);
        return;
    }
    if (name == "reserve"sv) {
        auto replace = [&](StringView group, Vector<ReservedKey>& bindings) {
            bindings.clear();
            if (auto keys = command.get_array(group); keys.has_value()) {
                keys->for_each([&](JsonValue const& value) {
                    if (!value.is_object())
                        return;
                    auto const& key = value.as_object();
                    bindings.append({ get_text(key, "key"sv), static_cast<unsigned>(get_number(key, "mods"sv)), get_id(key, "id"sv) });
                });
            }
        };
        replace("keys"sv, s_reserved_keys);
        replace("unhandled"sv, s_unhandled_keys);
        return;
    }
    if (name == "permission"sv) {
        auto prompt = get_id(command, "prompt"sv);
        auto answer = s_permission_answers.take(prompt);
        if (!answer.has_value())
            return;
        auto value = static_cast<int>(get_number(command, "answer"sv, -1));
        if (value >= 0) {
            if (auto key = get_text(command, "key"sv); !key.is_empty())
                s_site_decisions.set(key, value == 1);
        }
        (*answer)(value == 1 ? Web::Permissions::PromptOutcome::AllowOnce : Web::Permissions::PromptOutcome::Cancelled);
        return;
    }
    if (name == "dialog"sv) {
        auto id = get_id(command, "dialog"sv);
        auto dialog = s_dialogs.take(id);
        if (!dialog.has_value())
            return;
        auto* page = page_with_id(dialog->page);
        if (!page)
            return;
        auto accepted = get_flag(command, "ok"sv);
        if (dialog->kind == 0)
            page->view->alert_closed();
        else if (dialog->kind == 1)
            page->view->confirm_closed(accepted);
        else
            page->view->prompt_closed(accepted ? Optional<Utf16String> { Utf16String::from_utf8(MUST(String::from_byte_string(get_text(command, "text"sv)))) } : Optional<Utf16String> {});
        return;
    }
    if (name == "appearance"sv) {
        s_dark = get_flag(command, "dark"sv);
        for (auto& entry : s_pages) {
            if (!entry.value->closed)
                entry.value->view->update_palette();
        }
        return;
    }
    if (name == "clipboard_answer"sv) {
        if (auto read = s_clipboard_reads.take(get_id(command, "id"sv)); read.has_value())
            (*read)(get_text(command, "text"sv));
        return;
    }
    if (name == "notification_clicked"sv) {
        if (s_notifications && s_notifications->on_clicked)
            s_notifications->on_clicked(get_id(command, "id"sv));
        return;
    }
    if (name == "clipboard"sv) {
        // The shell's clipboard text, for a page's paste.
        Web::Clipboard::SystemClipboardItem item;
        item.system_clipboard_representations.empend("text/plain"_string, get_text(command, "text"sv));
        WebView::Application::the().insert_clipboard_item(move(item));
        return;
    }

    auto* page = page_with_id(page_id);
#ifndef AK_OS_WINDOWS
    if (s_offscreen && name == "frame"sv) {
        send_frame(page, get_id(command, "id"sv));
        return;
    }
    if (s_offscreen && name == "page_input"sv) {
        if (page)
            offscreen_input(*page, command);
        return;
    }
#endif
    if (name == "close"sv) {
        if (page)
            close_page(*page);
        // Every close gets its answer, also for a page already gone. close_page has waited for the window system.
        JsonObject closed;
        closed.set("page"sv, id_value(page_id));
        emit("closed"sv, move(closed));
        return;
    }
    if (name == "history"sv) {
        JsonObject answer;
        answer.set("id"sv, id_value(get_id(command, "id"sv)));
        if (page)
            answer.set("history"sv, navigation_history(*page));
        emit("history"sv, move(answer));
        return;
    }
    if (!page) {
        if (name == "console"sv)
            answer_console(get_id(command, "id"sv), {});
        if (name == "picture"sv) {
            JsonObject object;
            object.set("id"sv, id_value(get_id(command, "id"sv)));
            object.set("png"sv, JsonValue {});
            emit("picture"sv, move(object));
        }
        return;
    }

    if (name == "load"sv) {
        load(*page, get_text(command, "url"sv));
    } else if (name == "html"sv) {
        page->scheme_url = MUST(String::from_byte_string(get_text(command, "url"sv)));
        page->view->load_html(get_text(command, "html"sv));
        report_address(*page);
    } else if (name == "about"sv) {
        // Ladybird's own pages (its settings) under an openarc:// address.
        if (auto url = URL::Parser::basic_parse(get_text(command, "url"sv)); url.has_value())
            page->view->load_from_browser_ui(*url);
    } else if (name == "back"sv) {
        if (page->view->can_navigate_back())
            page->view->traverse_the_history_by_delta(-1);
    } else if (name == "forward"sv) {
        if (page->view->can_navigate_forward())
            page->view->traverse_the_history_by_delta(1);
    } else if (name == "reload"sv) {
        page->view->reload(get_flag(command, "nocache"sv) ? WebView::BypassCache::Yes : WebView::BypassCache::No);
    } else if (name == "stop"sv) {
        page->view->stop_loading();
    } else if (name == "hidden"sv) {
        set_hidden(*page, get_flag(command, "v"sv));
    } else if (name == "focus"sv) {
        if (get_flag(command, "v"sv))
            focus_page(*page);
        else
            page->wants_focus = false;
        page->view->set_has_system_focus(get_flag(command, "v"sv));
    } else if (name == "bounds"sv) {
        auto width = max(1, static_cast<int>(get_number(command, "w"sv, 1)));
        auto height = max(1, static_cast<int>(get_number(command, "h"sv, 1)));
        page->size = { width, height };
        if (page->window)
            OpenArcX11::set_bounds(page->window, static_cast<int>(get_number(command, "x"sv)), static_cast<int>(get_number(command, "y"sv)), width, height);
        page->view->set_viewport(page->size);
        paint_page(*page);
    } else if (name == "scale"sv) {
        page->view->set_scale(get_number(command, "v"sv, 1));
    } else if (name == "attach"sv) {
        attach_window(*page, get_id(command, "parent"sv));
    } else if (name == "find"sv) {
        auto text = Utf16String::from_utf8(MUST(String::from_byte_string(get_text(command, "text"sv))));
        if (text.is_empty()) {
            page->last_find.clear();
            page->view->find_in_page(Utf16String {}, CaseSensitivity::CaseInsensitive);
        } else if (!get_flag(command, "next"sv) || page->last_find != text) {
            page->last_find = text;
            page->view->find_in_page(text, CaseSensitivity::CaseInsensitive);
        } else if (get_flag(command, "forward"sv)) {
            page->view->find_in_page_next_match();
        } else {
            page->view->find_in_page_previous_match();
        }
    } else if (name == "stop_finding"sv) {
        page->last_find.clear();
        page->view->find_in_page(Utf16String {}, CaseSensitivity::CaseInsensitive);
        page->view->run_javascript("getSelection().removeAllRanges()"_string);
    } else if (name == "console"sv) {
        page->console_queue.append({ get_id(command, "id"sv), MUST(String::from_byte_string(get_text(command, "source"sv))) });
        run_next_console_input(*page);
    } else if (name == "picture"sv) {
        Gfx::FloatRect fraction { 0, 0, 1, 1 };
        if (auto values = command.get_array("fraction"sv); values.has_value() && values->size() == 4) {
            auto at = [&](size_t index) { return values->at(index).get_double_with_precision_loss().value_or(0); };
            fraction = { static_cast<float>(at(0)), static_cast<float>(at(1)), static_cast<float>(at(2)), static_cast<float>(at(3)) };
        }
        take_screenshot(*page, get_id(command, "id"sv), get_flag(command, "full"sv), fraction, get_number(command, "width"sv));
    } else if (name == "zoom"sv) {
        page->view->set_zoom(pow(1.2, get_number(command, "level"sv)));
    } else if (name == "mute"sv) {
        auto muted = get_flag(command, "v"sv);
        auto is_muted = page->view->page_mute_state() == Web::HTML::MuteState::Muted;
        if (is_muted != muted)
            page->view->toggle_page_mute_state();
    } else if (name == "exit_fullscreen"sv) {
        page->view->exit_fullscreen();
    } else if (name == "input"sv) {
        agent_input(*page, command);
    } else if (name == "select_answer"sv) {
        Optional<u32> chosen;
        if (auto value = command.get_double_with_precision_loss("id"sv); value.has_value())
            chosen = static_cast<u32>(*value);
        if (get_id(command, "request"sv) == page->select_request)
            page->view->select_dropdown_closed(chosen);
    } else if (name == "files"sv) {
        if (get_id(command, "request"sv) != page->file_request)
            return;
        Vector<Web::HTML::SelectedFile> files;
        if (auto paths = command.get_array("paths"sv); paths.has_value()) {
            paths->for_each([&](JsonValue const& path) {
                if (!path.is_string())
                    return;
                if (auto file = WebView::create_selected_file(path.as_string().to_byte_string()); !file.is_error())
                    files.append(file.release_value());
            });
        }
        page->view->file_picker_closed(move(files));
    } else if (name == "color"sv) {
        auto color = Gfx::Color::from_string(get_text(command, "color"sv));
        auto picker_id = get_id(command, "request"sv);
        if (color.has_value())
            page->view->color_picker_update(picker_id, color, Web::HTML::ColorPickerUpdateState::Update);
        page->view->color_picker_update(picker_id, color, Web::HTML::ColorPickerUpdateState::Closed);
    } else if (name == "context"sv) {
        context_command(*page, get_text(command, "command"sv));
    } else if (name == "devtools"sv) {
        // Ladybird's DevTools client opens on the active view: this page.
        s_last_focused_page = page->id;
        show_devtools();
    }
}

}

using namespace OpenArcHost;

#ifdef AK_OS_WINDOWS
// Windows hands a process no socket at a descriptor number: the shell listens on the loopback interface, and the host
// connects and proves it is the process the shell started with the token it was given.
static int connect_to_shell(int port, StringView token)
{
    WSADATA data {};
    if (WSAStartup(MAKEWORD(2, 2), &data) != 0)
        return -1;
    auto connection = socket(AF_INET, SOCK_STREAM, IPPROTO_TCP);
    if (connection == INVALID_SOCKET)
        return -1;
    sockaddr_in address {};
    address.sin_family = AF_INET;
    address.sin_port = htons(static_cast<u16>(port));
    address.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    if (connect(connection, reinterpret_cast<sockaddr*>(&address), sizeof(address)) != 0) {
        closesocket(connection);
        return -1;
    }
    BOOL no_delay = TRUE;
    setsockopt(connection, IPPROTO_TCP, TCP_NODELAY, reinterpret_cast<char const*>(&no_delay), sizeof(no_delay));
    auto line = ByteString::formatted("{}\n", token);
    if (::send(connection, line.characters(), static_cast<int>(line.length()), 0) != static_cast<int>(line.length())) {
        closesocket(connection);
        return -1;
    }
    return static_cast<int>(connection);
}
#endif

int main(int argc, char** argv)
{
    AK::set_rich_debug_enabled(false);
#ifndef AK_OS_WINDOWS
    // The shell reads and writes the socket on threads of its own; a closed socket ends the host, not a signal.
    signal(SIGPIPE, SIG_IGN);
#endif

    int fd = -1;
#ifdef AK_OS_WINDOWS
    int port = -1;
    ByteString token;
    // Pages draw at the screen's scale (its pixels per 96), as the shell's windows do; --openarc-scale= overrides.
    SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    s_scale = GetDpiForSystem() / 96.0;
#endif
    ByteString data_path;
    Vector<ByteString> ladybird_arguments;
    ladybird_arguments.append(argc > 0 ? argv[0] : "openarc-ladybird");
    for (int i = 1; i < argc; ++i) {
        StringView argument { argv[i], strlen(argv[i]) };
        if (argument.starts_with("--openarc-fd="sv)) {
            fd = argument.substring_view(13).to_number<int>().value_or(-1);
#ifdef AK_OS_WINDOWS
        } else if (argument.starts_with("--openarc-port="sv)) {
            port = argument.substring_view(15).to_number<int>().value_or(-1);
        } else if (argument.starts_with("--openarc-token="sv)) {
            token = argument.substring_view(16);
#endif
        } else if (argument.starts_with("--openarc-data="sv)) {
            data_path = argument.substring_view(15);
        } else if (argument.starts_with("--openarc-scale="sv)) {
            s_scale = argument.substring_view(16).to_number<double>().value_or(1.0);
#ifndef AK_OS_WINDOWS
        } else if (argument == "--openarc-offscreen"sv) {
            s_offscreen = true;
#endif
        } else if (argument == "--openarc-dark"sv) {
            s_dark = true;
        } else {
            ladybird_arguments.append(argument);
        }
    }
#ifdef AK_OS_WINDOWS
    if (port > 0)
        fd = connect_to_shell(port, token);
    if (fd < 0) {
        warnln("openarc-ladybird: no shell at --openarc-port= to talk to");
        return 1;
    }
    // Ladybird's event loop makes the socket non-blocking as it starts watching it.
    if (!OpenArcX11::open_display()) {
        warnln("openarc-ladybird: the page windows' thread did not start");
        return 1;
    }
#else
    if (fd < 0) {
        warnln("openarc-ladybird: no --openarc-fd= to talk to the shell on");
        return 1;
    }
    (void)fcntl(fd, F_SETFL, fcntl(fd, F_GETFL) | O_NONBLOCK);
    (void)fcntl(fd, F_SETFD, FD_CLOEXEC);
    if (!s_offscreen && !OpenArcX11::open_display()) {
        warnln("openarc-ladybird: no X display");
        return 1;
    }
#endif
    if (!data_path.is_empty())
        ladybird_arguments.append(ByteString::formatted("--profile-path={}", data_path));
    // Pages paint into memory the host reads, where it shows each frame in the page's X11 window.
    ladybird_arguments.append("--force-cpu-painting");

    Vector<StringView> argument_views;
    Vector<char*> argument_pointers;
    for (auto& argument : ladybird_arguments) {
        argument_views.append(argument.view());
        argument_pointers.append(const_cast<char*>(argument.characters()));
    }
    Main::Arguments main_arguments {
        .argc = static_cast<int>(argument_views.size()),
        .argv = argument_pointers.data(),
        .strings = argument_views.span(),
    };

    auto application = Application::create(main_arguments, Optional<ByteString> {});
    if (application.is_error()) {
        warnln("openarc-ladybird: Ladybird did not start: {}", application.error());
        return 1;
    }
    WebView::Application::the().file_downloader().owner_for_view = DownloadsObserver::owner_for_view;
    auto downloads_observer = make<DownloadsObserver>();
    // Each site's answer to a permission request comes from the shell's prompt, so Ladybird asks rather than deciding.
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

    Channel channel { fd };
    s_channel = &channel;
    channel.on_message = [](JsonObject const& command) { handle_command(command); };
    // The shell went away: so does the host, and Ladybird's helpers with their connections.
    channel.on_closed = [] { Core::EventLoop::current().quit(0); };

    RefPtr<Core::Notifier> x11_notifier;
    RefPtr<Core::Timer> x11_timer;
    if (!s_offscreen) {
        x11_notifier = Core::Notifier::construct(Core::Notifier::Kind::Socket, static_cast<Core::Notifier::NativeHandle>(OpenArcX11::connection_fd()), Core::Notifier::Type::Read);
        x11_notifier->on_activation = [] { OpenArcX11::process_events(handle_window_event); };
        // Events Xlib read while the host was writing wait in its queue, not on the socket.
        x11_timer = Core::Timer::create_repeating(AK::Duration::from_milliseconds(16), [] { OpenArcX11::process_events(handle_window_event); });
        x11_timer->start();
    }

    JsonObject ready;
    ready.set("history"sv, true);
    ready.set("confirms_close"sv, true);
    ready.set("offscreen"sv, s_offscreen);
    ready.set("version"sv, StringView { OPENARC_LADYBIRD_VERSION "-" OPENARC_LADYBIRD_COMMIT, sizeof(OPENARC_LADYBIRD_VERSION "-" OPENARC_LADYBIRD_COMMIT) - 1 });
    emit("ready"sv, move(ready));

    auto result = WebView::Application::the().execute();
    s_channel = nullptr;
    // The process ends right after; the application is kept, as in the Mac app: destroying it while pages are still
    // open crashed there in their connections' teardown.
    (void)downloads_observer.leak_ptr();
    (void)application.release_value().leak_ptr();
    if (result.is_error()) {
        warnln("openarc-ladybird: Ladybird stopped: {}", result.error());
        return 1;
    }
    _exit(result.value());
}
