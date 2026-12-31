/*
 * The Windows side of OpenArc's Ladybird host: linux/x11_surface.h's interface with Win32 windows. Each page is a
 * child window of the shell's page holder (a window of the shell's process), which shows the frames the Compositor
 * presents from memory and takes the page's pointer and keyboard input. The windows live on a thread of their own that
 * does nothing but pump their messages: a child window of another process shares its input queue with the shell's
 * window, so a host busy in Ladybird's event loop must never keep the shell waiting. The thread hands its events to
 * Ladybird's loop through a queue and a socket the loop watches, and reports each key as the X keysym, X keycode and
 * modifier state X would, so the host's key handling (linux/host_keys.cpp) serves both platforms. An input method's
 * composition goes to the page as its marked text (IMM32), a touchpad's scrolling as pixels, and what other apps drag
 * over a page (files, links, text) comes through OLE.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#include "x11_surface.h"
#include "keysyms.h"

#ifndef WIN32_LEAN_AND_MEAN
#    define WIN32_LEAN_AND_MEAN
#endif
#ifndef NOMINMAX
#    define NOMINMAX
#endif
#include <winsock2.h>
#include <windows.h>
#include <imm.h>
#include <ole2.h>
#include <shellapi.h>
#include <shlobj.h>
#include <windowsx.h>

#include <algorithm>
#include <atomic>
#include <cctype>
#include <chrono>
#include <cstdlib>
#include <cstring>
#include <deque>
#include <functional>
#include <future>
#include <map>
#include <memory>
#include <mutex>
#include <string>
#include <thread>
#include <vector>

namespace OpenArcX11 {

namespace {

constexpr wchar_t page_class_name[] = L"OpenArcLadybirdPage";
constexpr wchar_t control_class_name[] = L"OpenArcLadybirdControl";
// A call the main thread runs on the windows' thread: lParam points at a std::function<void()>.
constexpr UINT call_message = WM_APP + 1;
// The focused text field's caret moved: the input method's candidates follow it.
constexpr UINT caret_message = WM_APP + 2;
// Ladybird's Qt UI scrolls 40 pixels a line.
constexpr double pixels_per_line = 40;
// How long after a touchpad's fraction of a notch a whole notch still counts as its continuous scrolling.
constexpr auto precise_wheel_lasts = std::chrono::milliseconds(300);

// The system cursors' ids, which the headers declare as narrow strings unless UNICODE is defined.
template<typename Id>
LPCWSTR cursor_resource(Id id)
{
    return reinterpret_cast<LPCWSTR>(id);
}

struct WindowState {
    // The latest frame, as packed BGRA rows, and what shows around it.
    std::vector<std::uint8_t> pixels;
    int frame_width { 0 };
    int frame_height { 0 };
    std::uint32_t background { 0xffffff };
    HCURSOR cursor { nullptr };
    bool hide_cursor { false };
    bool tracking_leave { false };
    // The buttons (MK_ flags) pressed in the window and not yet released, as its own messages tell.
    WPARAM pressed { 0 };
    // When the wheel last turned less than a notch (a touchpad's continuous scrolling).
    std::chrono::steady_clock::time_point precise_wheel_at {};
    // The input method's composition, and the focused text field's caret in the window.
    bool composing { false };
    bool editing { false };
    RECT caret {};
};

// The page windows; the frame parts are written by the main thread and read by the windows' thread.
std::mutex s_windows_lock;
std::map<HWND, std::unique_ptr<WindowState>> s_windows;

HWND s_control { nullptr };
std::thread s_thread;

// Events for Ladybird's loop, and the socket pair that wakes it.
std::mutex s_events_lock;
std::deque<Event> s_events;
std::atomic<bool> s_wake_pending { false };
SOCKET s_wake_write { INVALID_SOCKET };
SOCKET s_wake_read { INVALID_SOCKET };

struct LastClick {
    HWND window { nullptr };
    int button { 0 };
    int x { 0 };
    int y { 0 };
    std::chrono::steady_clock::time_point at {};
    int count { 0 };
};
LastClick s_last_click;

void post(Event event)
{
    {
        std::lock_guard lock { s_events_lock };
        s_events.push_back(std::move(event));
    }
    if (!s_wake_pending.exchange(true)) {
        char byte = 1;
        send(s_wake_write, &byte, 1, 0);
    }
}

void run_on_thread(std::function<void()> const& function)
{
    if (!s_control)
        return;
    if (GetCurrentThreadId() == GetWindowThreadProcessId(s_control, nullptr)) {
        function();
        return;
    }
    SendMessageW(s_control, call_message, 0, reinterpret_cast<LPARAM>(&function));
}

WindowState* state_for(HWND window)
{
    auto it = s_windows.find(window);
    return it == s_windows.end() ? nullptr : it->second.get();
}

bool key_down(int key)
{
    return (GetKeyState(key) & 0x8000) != 0;
}

// X's modifier state for this moment, with the mouse buttons `mouse_keys` (a mouse message's MK_ flags) holds.
unsigned modifier_state(WPARAM mouse_keys, bool from_mouse_message)
{
    unsigned state = 0;
    if (key_down(VK_SHIFT))
        state |= ShiftMask;
    if (key_down(VK_CONTROL))
        state |= ControlMask;
    if (key_down(VK_MENU))
        state |= AltMask;
    if (key_down(VK_LWIN) || key_down(VK_RWIN))
        state |= SuperMask;
    bool left = from_mouse_message ? (mouse_keys & MK_LBUTTON) != 0 : key_down(VK_LBUTTON);
    bool middle = from_mouse_message ? (mouse_keys & MK_MBUTTON) != 0 : key_down(VK_MBUTTON);
    bool right = from_mouse_message ? (mouse_keys & MK_RBUTTON) != 0 : key_down(VK_RBUTTON);
    if (left)
        state |= Button1Mask;
    if (middle)
        state |= Button2Mask;
    if (right)
        state |= Button3Mask;
    return state;
}

unsigned button_mask(int button)
{
    switch (button) {
    case 1:
        return Button1Mask;
    case 2:
        return Button2Mask;
    case 3:
        return Button3Mask;
    default:
        return 0;
    }
}

int click_count_for(HWND window, int button, int x, int y)
{
    auto now = std::chrono::steady_clock::now();
    auto close_in_time = now - s_last_click.at < std::chrono::milliseconds(GetDoubleClickTime());
    auto close_by = std::abs(x - s_last_click.x) <= GetSystemMetrics(SM_CXDOUBLECLK) / 2
        && std::abs(y - s_last_click.y) <= GetSystemMetrics(SM_CYDOUBLECLK) / 2;
    if (s_last_click.window == window && s_last_click.button == button && close_in_time && close_by)
        s_last_click.count++;
    else
        s_last_click.count = 1;
    s_last_click.window = window;
    s_last_click.button = button;
    s_last_click.x = x;
    s_last_click.y = y;
    s_last_click.at = now;
    return s_last_click.count;
}

void fill_position(Event& event, HWND window, int x, int y)
{
    event.window = reinterpret_cast<std::uint64_t>(window);
    event.x = x;
    event.y = y;
    POINT screen { x, y };
    ClientToScreen(window, &screen);
    event.root_x = screen.x;
    event.root_y = screen.y;
}

// Windows' set-1 scan code (with its E0 prefix as `extended`) as the evdev code X's keycode is 8 above; the main
// block's codes are the same in both.
unsigned evdev_code(unsigned scan, bool extended, unsigned virtual_key)
{
    if (virtual_key == VK_PAUSE)
        return 119;
    if (!extended)
        return scan;
    switch (scan) {
    case 0x1c:
        return 96; // KEY_KPENTER
    case 0x1d:
        return 97; // KEY_RIGHTCTRL
    case 0x35:
        return 98; // KEY_KPSLASH
    case 0x37:
        return 99; // KEY_SYSRQ
    case 0x38:
        return 100; // KEY_RIGHTALT
    case 0x47:
        return 102; // KEY_HOME
    case 0x48:
        return 103; // KEY_UP
    case 0x49:
        return 104; // KEY_PAGEUP
    case 0x4b:
        return 105; // KEY_LEFT
    case 0x4d:
        return 106; // KEY_RIGHT
    case 0x4f:
        return 107; // KEY_END
    case 0x50:
        return 108; // KEY_DOWN
    case 0x51:
        return 109; // KEY_PAGEDOWN
    case 0x52:
        return 110; // KEY_INSERT
    case 0x53:
        return 111; // KEY_DELETE
    case 0x5b:
        return 125; // KEY_LEFTMETA
    case 0x5c:
        return 126; // KEY_RIGHTMETA
    case 0x5d:
        return 127; // KEY_COMPOSE
    default:
        return 0;
    }
}

// The keysym of a key that types no character (0 for one that does).
unsigned function_keysym(unsigned virtual_key, unsigned scan, bool extended)
{
    if (virtual_key >= VK_F1 && virtual_key <= VK_F24)
        return XK_F1 + (virtual_key - VK_F1);
    if (virtual_key >= VK_NUMPAD0 && virtual_key <= VK_NUMPAD9)
        return XK_KP_0 + (virtual_key - VK_NUMPAD0);
    switch (virtual_key) {
    case VK_BACK:
        return XK_BackSpace;
    case VK_TAB:
        return XK_Tab;
    case VK_RETURN:
        return extended ? XK_KP_Enter : XK_Return;
    case VK_ESCAPE:
        return XK_Escape;
    case VK_SHIFT:
        return scan == 0x36 ? XK_Shift_R : XK_Shift_L;
    case VK_LSHIFT:
        return XK_Shift_L;
    case VK_RSHIFT:
        return XK_Shift_R;
    case VK_CONTROL:
        return extended ? XK_Control_R : XK_Control_L;
    case VK_LCONTROL:
        return XK_Control_L;
    case VK_RCONTROL:
        return XK_Control_R;
    case VK_MENU:
        return extended ? XK_Alt_R : XK_Alt_L;
    case VK_LMENU:
        return XK_Alt_L;
    case VK_RMENU:
        return XK_Alt_R;
    case VK_LWIN:
        return XK_Super_L;
    case VK_RWIN:
        return XK_Super_R;
    case VK_APPS:
        return XK_Menu;
    case VK_PAUSE:
        return XK_Pause;
    case VK_CAPITAL:
        return XK_Caps_Lock;
    case VK_NUMLOCK:
        return XK_Num_Lock;
    case VK_SCROLL:
        return XK_Scroll_Lock;
    case VK_SNAPSHOT:
        return XK_Print;
    // Without the E0 prefix these come from the keypad, with Num Lock off.
    case VK_PRIOR:
        return extended ? XK_Page_Up : XK_KP_Page_Up;
    case VK_NEXT:
        return extended ? XK_Page_Down : XK_KP_Page_Down;
    case VK_END:
        return extended ? XK_End : XK_KP_End;
    case VK_HOME:
        return extended ? XK_Home : XK_KP_Home;
    case VK_LEFT:
        return extended ? XK_Left : XK_KP_Left;
    case VK_UP:
        return extended ? XK_Up : XK_KP_Up;
    case VK_RIGHT:
        return extended ? XK_Right : XK_KP_Right;
    case VK_DOWN:
        return extended ? XK_Down : XK_KP_Down;
    case VK_INSERT:
        return extended ? XK_Insert : XK_KP_Insert;
    case VK_DELETE:
        return extended ? XK_Delete : XK_KP_Delete;
    case VK_CLEAR:
        return 0xff0b; // XK_Clear
    case VK_MULTIPLY:
        return XK_KP_Multiply;
    case VK_ADD:
        return XK_KP_Add;
    case VK_SUBTRACT:
        return XK_KP_Subtract;
    case VK_DECIMAL:
        return XK_KP_Decimal;
    case VK_DIVIDE:
        return XK_KP_Divide;
    default:
        return 0;
    }
}

// The character a key types with no modifiers, as its keysym: a letter's lower case.
unsigned base_character_keysym(unsigned virtual_key)
{
    if (virtual_key >= 'A' && virtual_key <= 'Z')
        return XK_a + (virtual_key - 'A');
    if (virtual_key >= '0' && virtual_key <= '9')
        return XK_0 + (virtual_key - '0');
    if (virtual_key == VK_SPACE)
        return XK_space;
    auto character = MapVirtualKeyW(virtual_key, MAPVK_VK_TO_CHAR) & 0x7fff;
    if (character >= 'A' && character <= 'Z')
        character += 'a' - 'A';
    return keysym_for_code_point(character);
}

void append_utf8(std::string& out, std::uint32_t code_point)
{
    if (code_point < 0x80) {
        out += static_cast<char>(code_point);
    } else if (code_point < 0x800) {
        out += static_cast<char>(0xc0 | (code_point >> 6));
        out += static_cast<char>(0x80 | (code_point & 0x3f));
    } else if (code_point < 0x10000) {
        out += static_cast<char>(0xe0 | (code_point >> 12));
        out += static_cast<char>(0x80 | ((code_point >> 6) & 0x3f));
        out += static_cast<char>(0x80 | (code_point & 0x3f));
    } else {
        out += static_cast<char>(0xf0 | (code_point >> 18));
        out += static_cast<char>(0x80 | ((code_point >> 12) & 0x3f));
        out += static_cast<char>(0x80 | ((code_point >> 6) & 0x3f));
        out += static_cast<char>(0x80 | (code_point & 0x3f));
    }
}

// The code points of UTF-16 text, the printable ones only.
std::vector<std::uint32_t> printable_code_points(std::wstring const& text)
{
    std::vector<std::uint32_t> code_points;
    for (size_t i = 0; i < text.size(); ++i) {
        std::uint32_t unit = text[i];
        if (unit >= 0xd800 && unit <= 0xdbff && i + 1 < text.size() && text[i + 1] >= 0xdc00 && text[i + 1] <= 0xdfff) {
            unit = 0x10000 + ((unit - 0xd800) << 10) + (text[i + 1] - 0xdc00);
            ++i;
        }
        if (unit < 0x20 || unit == 0x7f)
            continue;
        code_points.push_back(unit);
    }
    return code_points;
}

void post_key(HWND window, bool down, WPARAM wparam, LPARAM lparam, std::wstring const& typed)
{
    auto virtual_key = static_cast<unsigned>(wparam);
    auto scan = static_cast<unsigned>((lparam >> 16) & 0xff);
    bool extended = (lparam >> 24) & 1;
    Event event;
    event.type = down ? Event::Type::KeyDown : Event::Type::KeyUp;
    event.window = reinterpret_cast<std::uint64_t>(window);
    event.state = modifier_state(0, false);
    event.repeat = down && ((lparam >> 30) & 1);
    auto code = evdev_code(scan, extended, virtual_key);
    event.keycode = code ? code + 8 : 0;
    auto code_points = printable_code_points(typed);
    // AltGr is Control with Alt on Windows; what it types is text, not a shortcut.
    if (!code_points.empty() && key_down(VK_RMENU) && key_down(VK_LCONTROL))
        event.state &= ~(ControlMask | AltMask);
    if (auto keysym = function_keysym(virtual_key, scan, extended)) {
        event.keysym = keysym;
        event.base_keysym = keysym;
    } else {
        event.base_keysym = base_character_keysym(virtual_key);
        event.keysym = code_points.size() == 1 ? keysym_for_code_point(code_points[0]) : event.base_keysym;
        if (code_points.empty() && (event.state & ShiftMask) && event.keysym >= XK_a && event.keysym <= XK_z)
            event.keysym -= XK_a - XK_A;
    }
    if (code_points.size() == 1)
        event.code_point = code_points[0];
    for (auto code_point : code_points)
        append_utf8(event.text, code_point);
    post(std::move(event));
}

// Text that came without a key of ours (an input method's commit, Alt with keypad digits): typed as it is.
void post_text(HWND window, std::wstring const& typed)
{
    auto code_points = printable_code_points(typed);
    if (code_points.empty())
        return;
    Event event;
    event.type = Event::Type::KeyDown;
    event.window = reinterpret_cast<std::uint64_t>(window);
    for (auto code_point : code_points)
        append_utf8(event.text, code_point);
    post(std::move(event));
}

std::string utf8_of(std::wstring const& text)
{
    std::string utf8;
    for (auto code_point : printable_code_points(text))
        append_utf8(utf8, code_point);
    return utf8;
}

// A file's path as its address: file:///C:/folder/name, the separators turned and what URLs may not hold escaped.
std::string file_uri(std::wstring const& path)
{
    std::string uri = "file:///";
    std::string utf8;
    for (auto code_point : printable_code_points(path))
        append_utf8(utf8, code_point == '\\' ? '/' : code_point);
    static constexpr char hex[] = "0123456789ABCDEF";
    for (unsigned char c : utf8) {
        if (std::isalnum(c) || std::strchr("/:-._~", c)) {
            uri += static_cast<char>(c);
        } else {
            uri += '%';
            uri += hex[c >> 4];
            uri += hex[c & 15];
        }
    }
    return uri;
}

// What another app drags over a page: its files' and link's addresses, and its plain text.
struct Dragged {
    std::vector<std::string> uris;
    std::string text;

    bool empty() const { return uris.empty() && text.empty(); }
};

// The UTF-16 text an HGLOBAL of the data object holds, up to its end or its first NUL.
std::wstring global_text(IDataObject* data, CLIPFORMAT format)
{
    FORMATETC request { format, nullptr, DVASPECT_CONTENT, -1, TYMED_HGLOBAL };
    STGMEDIUM medium {};
    if (FAILED(data->GetData(&request, &medium)))
        return {};
    std::wstring text;
    if (auto* units = static_cast<wchar_t const*>(GlobalLock(medium.hGlobal))) {
        auto capacity = GlobalSize(medium.hGlobal) / sizeof(wchar_t);
        text.assign(units, std::find(units, units + capacity, L'\0'));
        GlobalUnlock(medium.hGlobal);
    }
    ReleaseStgMedium(&medium);
    return text;
}

std::wstring trimmed(std::wstring const& text)
{
    auto first = text.find_first_not_of(L" \t\r\n");
    if (first == std::wstring::npos)
        return {};
    return text.substr(first, text.find_last_not_of(L" \t\r\n") - first + 1);
}

Dragged read_dragged(IDataObject* data)
{
    Dragged dragged;
    FORMATETC files { CF_HDROP, nullptr, DVASPECT_CONTENT, -1, TYMED_HGLOBAL };
    STGMEDIUM medium {};
    if (SUCCEEDED(data->GetData(&files, &medium))) {
        auto drop = static_cast<HDROP>(medium.hGlobal);
        auto count = DragQueryFileW(drop, 0xffffffff, nullptr, 0);
        for (UINT i = 0; i < count; ++i) {
            auto length = DragQueryFileW(drop, i, nullptr, 0);
            std::wstring path(length + 1, L'\0');
            DragQueryFileW(drop, i, path.data(), length + 1);
            path.resize(length);
            dragged.uris.push_back(file_uri(path));
        }
        ReleaseStgMedium(&medium);
    }
    // A link: a browser's (its address in the shell's format, CFSTR_INETURLW) or text that is one web address.
    static auto const link_format = static_cast<CLIPFORMAT>(RegisterClipboardFormatW(L"UniformResourceLocatorW"));
    auto text = global_text(data, CF_UNICODETEXT);
    auto link = trimmed(global_text(data, link_format));
    if (link.empty()) {
        auto candidate = trimmed(text);
        bool web = candidate.rfind(L"http://", 0) == 0 || candidate.rfind(L"https://", 0) == 0;
        if (web && candidate.find_first_of(L" \t\r\n") == std::wstring::npos)
            link = candidate;
    }
    if (!link.empty())
        dragged.uris.push_back(utf8_of(link));
    if (text.empty())
        text = link;
    // The text keeps its lines.
    for (size_t i = 0; i < text.size(); ++i) {
        std::uint32_t unit = text[i];
        if (unit >= 0xd800 && unit <= 0xdbff && i + 1 < text.size() && text[i + 1] >= 0xdc00 && text[i + 1] <= 0xdfff) {
            unit = 0x10000 + ((unit - 0xd800) << 10) + (text[i + 1] - 0xdc00);
            ++i;
        }
        if (unit == '\r')
            continue;
        if (unit < 0x20 && unit != '\n' && unit != '\t')
            continue;
        append_utf8(dragged.text, unit);
    }
    return dragged;
}

// Pages take what other apps drag over them through OLE: files, links and text.
class DropTarget final : public IDropTarget {
public:
    explicit DropTarget(HWND window)
        : m_window(window)
    {
    }

    HRESULT STDMETHODCALLTYPE QueryInterface(REFIID interface_id, void** object) override
    {
        if (interface_id == IID_IUnknown || interface_id == IID_IDropTarget) {
            *object = static_cast<IDropTarget*>(this);
            AddRef();
            return S_OK;
        }
        *object = nullptr;
        return E_NOINTERFACE;
    }

    ULONG STDMETHODCALLTYPE AddRef() override { return ++m_references; }

    ULONG STDMETHODCALLTYPE Release() override
    {
        auto references = --m_references;
        if (!references)
            delete this;
        return references;
    }

    HRESULT STDMETHODCALLTYPE DragEnter(IDataObject* data, DWORD keys, POINTL point, DWORD* effect) override
    {
        m_dragged = read_dragged(data);
        m_last = point;
        if (!m_dragged.empty())
            post_drag(Event::Type::DragEnter, keys, point, m_dragged);
        *effect = effect_for(*effect);
        return S_OK;
    }

    HRESULT STDMETHODCALLTYPE DragOver(DWORD keys, POINTL point, DWORD* effect) override
    {
        if (!m_dragged.empty() && (point.x != m_last.x || point.y != m_last.y))
            post_drag(Event::Type::DragMove, keys, point, {});
        m_last = point;
        *effect = effect_for(*effect);
        return S_OK;
    }

    HRESULT STDMETHODCALLTYPE DragLeave() override
    {
        if (!m_dragged.empty())
            post_drag(Event::Type::DragLeave, 0, m_last, {});
        m_dragged = {};
        return S_OK;
    }

    HRESULT STDMETHODCALLTYPE Drop(IDataObject* data, DWORD keys, POINTL point, DWORD* effect) override
    {
        // Some apps put their data on the object only for the drop.
        auto dragged = read_dragged(data);
        if (dragged.empty())
            dragged = std::move(m_dragged);
        m_dragged = {};
        *effect = dragged.empty() ? DROPEFFECT_NONE : effect_for(*effect, false);
        if (!dragged.empty())
            post_drag(Event::Type::Drop, keys, point, std::move(dragged));
        return S_OK;
    }

private:
    DWORD effect_for(DWORD allowed, bool check_dragged = true) const
    {
        if (check_dragged && m_dragged.empty())
            return DROPEFFECT_NONE;
        if (allowed & DROPEFFECT_COPY)
            return DROPEFFECT_COPY;
        if (allowed & DROPEFFECT_LINK)
            return DROPEFFECT_LINK;
        return DROPEFFECT_NONE;
    }

    void post_drag(Event::Type type, DWORD keys, POINTL point, Dragged dragged)
    {
        POINT client { point.x, point.y };
        ScreenToClient(m_window, &client);
        Event event;
        event.type = type;
        fill_position(event, m_window, client.x, client.y);
        event.state = modifier_state(keys, true);
        event.uris = std::move(dragged.uris);
        event.text = std::move(dragged.text);
        post(std::move(event));
    }

    HWND m_window;
    std::atomic<ULONG> m_references { 1 };
    Dragged m_dragged;
    POINTL m_last {};
};

std::wstring composition_text(HIMC context, DWORD which)
{
    auto bytes = ImmGetCompositionStringW(context, which, nullptr, 0);
    if (bytes <= 0)
        return {};
    std::wstring text(static_cast<size_t>(bytes) / sizeof(wchar_t), L'\0');
    ImmGetCompositionStringW(context, which, text.data(), static_cast<DWORD>(bytes));
    return text;
}

// The input method's composition and candidate windows beside the focused text field's caret.
void place_candidates(HWND window)
{
    RECT caret {};
    {
        std::lock_guard lock { s_windows_lock };
        auto* state = state_for(window);
        if (!state || !state->editing)
            return;
        caret = state->caret;
    }
    auto context = ImmGetContext(window);
    if (!context)
        return;
    COMPOSITIONFORM composition {};
    composition.dwStyle = CFS_POINT;
    composition.ptCurrentPos = { caret.left, caret.top };
    ImmSetCompositionWindow(context, &composition);
    CANDIDATEFORM candidates {};
    candidates.dwIndex = 0;
    candidates.dwStyle = CFS_EXCLUDE;
    candidates.ptCurrentPos = { caret.left, caret.bottom };
    candidates.rcArea = caret;
    ImmSetCandidateWindow(context, &candidates);
    ImmReleaseContext(window, context);
}

// The keyboard's language is each thread's own, and the pages' thread is not the shell's. Win+Space changes the language
// of the thread with the keyboard, but counts the next one from the window in front, the shell's: while the shell kept
// its own, every press led to the same language and the others were out of reach. So both keep one language: a page tells
// the shell's holder of a change (page_language, Desktop/openarc-native/src/windows.rs), as Windows sends a request made
// of the shell's window back to the thread with the keyboard, and a page that takes the keyboard takes the shell's.
constexpr UINT page_language = WM_APP + 0x24;

struct ToldLanguage {
    HKL language { nullptr };
    std::chrono::steady_clock::time_point at {};
};
ToldLanguage s_told_language;

HKL shell_language(HWND window)
{
    return GetKeyboardLayout(GetWindowThreadProcessId(GetParent(window), nullptr));
}

void tell_shell_language(HWND window, HKL language)
{
    if (shell_language(window) == language)
        return;
    s_told_language = { language, std::chrono::steady_clock::now() };
    PostMessageW(GetParent(window), page_language, 0, reinterpret_cast<LPARAM>(language));
}

void take_shell_language(HWND window)
{
    auto const own = GetKeyboardLayout(0);
    auto const shells = shell_language(window);
    // The shell has not taken this page's change yet: its language is the one before.
    bool const told = s_told_language.language == own
        && std::chrono::steady_clock::now() - s_told_language.at < std::chrono::seconds(1);
    if (shells && shells != own && !told)
        PostMessageW(window, WM_INPUTLANGCHANGEREQUEST, 0, reinterpret_cast<LPARAM>(shells));
}

void post_input_method(HWND window, std::wstring const& committed, std::wstring const& preedit)
{
    Event event;
    event.type = Event::Type::InputMethod;
    event.window = reinterpret_cast<std::uint64_t>(window);
    event.text = utf8_of(committed);
    event.preedit = utf8_of(preedit);
    post(std::move(event));
}

// Pixels a wheel's 120th of a notch scrolls: the system's lines a notch (characters, sideways) of 40 pixels each, or
// the window's height for a page a notch.
double wheel_pixels_per_tick(HWND window, bool sideways)
{
    UINT lines = 3;
    SystemParametersInfoW(sideways ? SPI_GETWHEELSCROLLCHARS : SPI_GETWHEELSCROLLLINES, 0, &lines, 0);
    if (lines == WHEEL_PAGESCROLL) {
        RECT client {};
        GetClientRect(window, &client);
        return static_cast<double>(sideways ? client.right : client.bottom) / WHEEL_DELTA;
    }
    return lines * pixels_per_line / WHEEL_DELTA;
}

// The MK_ flag of a button number (X's: 1 left, 2 middle, 3 right; 8 and 9 the side buttons).
WPARAM mouse_key(int button)
{
    switch (button) {
    case 1:
        return MK_LBUTTON;
    case 2:
        return MK_MBUTTON;
    case 3:
        return MK_RBUTTON;
    case 8:
        return MK_XBUTTON1;
    case 9:
        return MK_XBUTTON2;
    default:
        return 0;
    }
}

void post_mouse(HWND window, Event::Type type, int button, WPARAM wparam, LPARAM lparam)
{
    if (type == Event::Type::MouseDown || type == Event::Type::MouseUp) {
        std::lock_guard lock { s_windows_lock };
        if (auto* state = state_for(window)) {
            if (type == Event::Type::MouseDown)
                state->pressed |= mouse_key(button);
            else
                state->pressed &= ~mouse_key(button);
        }
    }
    Event event;
    event.type = type;
    fill_position(event, window, GET_X_LPARAM(lparam), GET_Y_LPARAM(lparam));
    event.state = modifier_state(GET_KEYSTATE_WPARAM(wparam), true);
    event.button = button;
    // X's state is the one before the event: a press leaves its button out, a release still has it.
    if (type == Event::Type::MouseDown) {
        event.state &= ~button_mask(button);
        event.click_count = click_count_for(window, button, event.x, event.y);
        if (GetFocus() != window)
            SetFocus(window);
        SetCapture(window);
    } else if (type == Event::Type::MouseUp) {
        event.state |= button_mask(button);
        event.click_count = s_last_click.count;
        if (!(GET_KEYSTATE_WPARAM(wparam) & (MK_LBUTTON | MK_MBUTTON | MK_RBUTTON | MK_XBUTTON1 | MK_XBUTTON2)))
            ReleaseCapture();
    }
    post(std::move(event));
}

// Draws the latest frame into `dc`, and the page's background where it does not reach yet.
void draw_frame(HWND window, HDC dc)
{
    RECT client {};
    GetClientRect(window, &client);
    std::lock_guard lock { s_windows_lock };
    auto* state = state_for(window);
    if (!state)
        return;
    int width = 0;
    int height = 0;
    if (!state->pixels.empty() && state->frame_width > 0 && state->frame_height > 0) {
        width = state->frame_width;
        height = state->frame_height;
        BITMAPINFO info {};
        info.bmiHeader.biSize = sizeof(info.bmiHeader);
        info.bmiHeader.biWidth = width;
        // Negative: the rows go from the top down.
        info.bmiHeader.biHeight = -height;
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        info.bmiHeader.biCompression = BI_RGB;
        SetDIBitsToDevice(dc, 0, 0, width, height, 0, 0, 0, height, state->pixels.data(), &info, DIB_RGB_COLORS);
    }
    // What the frame does not cover yet (a window grown before the next frame) shows the page's background.
    auto background = state->background;
    auto brush = CreateSolidBrush(RGB((background >> 16) & 0xff, (background >> 8) & 0xff, background & 0xff));
    if (client.right > width) {
        RECT right { width, 0, client.right, client.bottom };
        FillRect(dc, &right, brush);
    }
    if (client.bottom > height) {
        RECT bottom { 0, height, std::min<LONG>(width, client.right), client.bottom };
        FillRect(dc, &bottom, brush);
    }
    DeleteObject(brush);
}

void paint_window(HWND window)
{
    PAINTSTRUCT paint {};
    auto dc = BeginPaint(window, &paint);
    draw_frame(window, dc);
    EndPaint(window, &paint);
}

LRESULT CALLBACK page_procedure(HWND window, UINT message, WPARAM wparam, LPARAM lparam)
{
    switch (message) {
    case WM_ERASEBKGND:
        // The frame paints every pixel.
        return 1;
    case WM_PAINT:
        paint_window(window);
        return 0;
    case WM_PRINTCLIENT:
        // PrintWindow's picture of the window (the checks' captures of the shell).
        draw_frame(window, reinterpret_cast<HDC>(wparam));
        return 0;
    case WM_SETCURSOR:
        if (LOWORD(lparam) == HTCLIENT) {
            std::lock_guard lock { s_windows_lock };
            if (auto* state = state_for(window)) {
                SetCursor(state->hide_cursor ? nullptr : state->cursor ? state->cursor : LoadCursorW(nullptr, cursor_resource(IDC_ARROW)));
                return TRUE;
            }
        }
        break;
    case WM_MOUSEACTIVATE:
        // A click in the page activates the shell's window, as a click in its own content does.
        return MA_ACTIVATE;
    case WM_MOUSEMOVE: {
        {
            std::lock_guard lock { s_windows_lock };
            // A move without a button the window saw pressed and not released is the system reading the real
            // pointer again (as it does when the press takes the capture) while another program sent the press,
            // not the press moving: the page would take the distance to the real pointer for a drag of what was
            // pressed (a link) and never get the click.
            if (auto* state = state_for(window); state && (state->pressed & ~GET_KEYSTATE_WPARAM(wparam)) != 0)
                return 0;
            if (auto* state = state_for(window); state && !state->tracking_leave) {
                TRACKMOUSEEVENT track { sizeof(track), TME_LEAVE, window, 0 };
                if (TrackMouseEvent(&track))
                    state->tracking_leave = true;
            }
        }
        post_mouse(window, Event::Type::MouseMove, 0, wparam, lparam);
        return 0;
    }
    case WM_CAPTURECHANGED:
        // A press whose release went elsewhere (the capture taken away) is over.
        if (reinterpret_cast<HWND>(lparam) != window) {
            std::lock_guard lock { s_windows_lock };
            if (auto* state = state_for(window))
                state->pressed = 0;
        }
        break;
    case WM_MOUSELEAVE: {
        {
            std::lock_guard lock { s_windows_lock };
            if (auto* state = state_for(window))
                state->tracking_leave = false;
        }
        Event event;
        event.type = Event::Type::Leave;
        event.window = reinterpret_cast<std::uint64_t>(window);
        post(std::move(event));
        return 0;
    }
    case WM_LBUTTONDOWN:
    case WM_LBUTTONDBLCLK:
        post_mouse(window, Event::Type::MouseDown, 1, wparam, lparam);
        return 0;
    case WM_MBUTTONDOWN:
    case WM_MBUTTONDBLCLK:
        post_mouse(window, Event::Type::MouseDown, 2, wparam, lparam);
        return 0;
    case WM_RBUTTONDOWN:
    case WM_RBUTTONDBLCLK:
        post_mouse(window, Event::Type::MouseDown, 3, wparam, lparam);
        return 0;
    case WM_XBUTTONDOWN:
    case WM_XBUTTONDBLCLK:
        post_mouse(window, Event::Type::MouseDown, GET_XBUTTON_WPARAM(wparam) == XBUTTON1 ? 8 : 9, wparam, lparam);
        return TRUE;
    case WM_LBUTTONUP:
        post_mouse(window, Event::Type::MouseUp, 1, wparam, lparam);
        return 0;
    case WM_MBUTTONUP:
        post_mouse(window, Event::Type::MouseUp, 2, wparam, lparam);
        return 0;
    case WM_RBUTTONUP:
        post_mouse(window, Event::Type::MouseUp, 3, wparam, lparam);
        return 0;
    case WM_XBUTTONUP:
        post_mouse(window, Event::Type::MouseUp, GET_XBUTTON_WPARAM(wparam) == XBUTTON1 ? 8 : 9, wparam, lparam);
        return TRUE;
    case WM_MOUSEWHEEL:
    case WM_MOUSEHWHEEL: {
        POINT point { GET_X_LPARAM(lparam), GET_Y_LPARAM(lparam) };
        ScreenToClient(window, &point);
        Event event;
        event.type = Event::Type::Wheel;
        fill_position(event, window, point.x, point.y);
        event.state = modifier_state(GET_KEYSTATE_WPARAM(wparam), true);
        auto delta = GET_WHEEL_DELTA_WPARAM(wparam);
        if (!delta)
            return 0;
        {
            // A touchpad (and a free-spinning wheel) turns less than a notch at a time: that scrolls as far,
            // continuously, as a touchpad does in other apps; whole notches scroll in steps.
            std::lock_guard lock { s_windows_lock };
            auto* state = state_for(window);
            if (!state)
                return 0;
            auto now = std::chrono::steady_clock::now();
            if (delta % WHEEL_DELTA != 0)
                state->precise_wheel_at = now;
            event.wheel_precise = now - state->precise_wheel_at < precise_wheel_lasts;
        }
        // Up turns positive on Windows, and right; Ladybird's distances count down and right.
        bool sideways = message == WM_MOUSEHWHEEL;
        double ticks = sideways ? delta : -delta;
        auto pixels = ticks * wheel_pixels_per_tick(window, sideways);
        if (sideways) {
            event.wheel_ticks_x = ticks;
            event.wheel_pixels_x = pixels;
        } else {
            event.wheel_ticks_y = ticks;
            event.wheel_pixels_y = pixels;
        }
        post(std::move(event));
        return 0;
    }
    case WM_KEYUP:
    case WM_SYSKEYUP:
        if (wparam != VK_PROCESSKEY)
            post_key(window, false, wparam, lparam, {});
        // Alt alone would open the shell window's system menu.
        return 0;
    case WM_KEYDOWN:
    case WM_SYSKEYDOWN:
        // The keys come through the thread's loop, which joins each with the text it types (handle_key_down).
        if (wparam == VK_F4 && message == WM_SYSKEYDOWN && !key_down(VK_CONTROL) && !key_down(VK_SHIFT))
            PostMessageW(GetAncestor(window, GA_ROOT), WM_SYSCOMMAND, SC_CLOSE, 0);
        return 0;
    case WM_CHAR: {
        // A character with no key of ours before it.
        wchar_t unit = static_cast<wchar_t>(wparam);
        static wchar_t high_surrogate = 0;
        if (unit >= 0xd800 && unit <= 0xdbff) {
            high_surrogate = unit;
            return 0;
        }
        std::wstring text;
        if (high_surrogate && unit >= 0xdc00 && unit <= 0xdfff)
            text += high_surrogate;
        high_surrogate = 0;
        text += unit;
        post_text(window, text);
        return 0;
    }
    case WM_SYSCHAR:
    case WM_DEADCHAR:
    case WM_SYSDEADCHAR:
        return 0;
    case WM_SETFOCUS:
    case WM_KILLFOCUS: {
        Event event;
        event.type = message == WM_SETFOCUS ? Event::Type::Focused : Event::Type::Unfocused;
        event.window = reinterpret_cast<std::uint64_t>(window);
        post(std::move(event));
        if (message == WM_SETFOCUS)
            take_shell_language(window);
        return 0;
    }
    case WM_INPUTLANGCHANGE:
        tell_shell_language(window, reinterpret_cast<HKL>(lparam));
        break;
    case WM_IME_SETCONTEXT:
        // The page shows the composition as its marked text; the input method shows only its candidates.
        lparam &= ~ISC_SHOWUICOMPOSITIONWINDOW;
        break;
    case WM_IME_STARTCOMPOSITION: {
        {
            std::lock_guard lock { s_windows_lock };
            if (auto* state = state_for(window))
                state->composing = true;
        }
        place_candidates(window);
        return 0;
    }
    case WM_IME_COMPOSITION: {
        // What the input method committed and what it is still composing; left to DefWindowProcW, the commit would come
        // back as characters too.
        std::wstring committed;
        std::wstring preedit;
        if (auto context = ImmGetContext(window)) {
            if (lparam & GCS_RESULTSTR)
                committed = composition_text(context, GCS_RESULTSTR);
            if (lparam & GCS_COMPSTR)
                preedit = composition_text(context, GCS_COMPSTR);
            ImmReleaseContext(window, context);
        }
        post_input_method(window, committed, preedit);
        place_candidates(window);
        return 0;
    }
    case WM_IME_ENDCOMPOSITION: {
        // A composition dropped without a commit (Escape) leaves no marked text behind.
        bool composing = false;
        {
            std::lock_guard lock { s_windows_lock };
            if (auto* state = state_for(window)) {
                composing = state->composing;
                state->composing = false;
            }
        }
        if (composing)
            post_input_method(window, {}, {});
        return 0;
    }
    case WM_IME_CHAR:
        // Committed text came in WM_IME_COMPOSITION already.
        return 0;
    case WM_COPYDATA: {
        // A check's composition, where no input method with one is installed (OPENARC_LADYBIRD_TEST_INPUT=1 only):
        // the marked text, a NUL, then the committed text, in UTF-16, as WM_IME_COMPOSITION would read them.
        static bool const accepted = [] {
            wchar_t value[2] {};
            return GetEnvironmentVariableW(L"OPENARC_LADYBIRD_TEST_INPUT", value, 2) == 1 && value[0] == L'1';
        }();
        auto const* data = reinterpret_cast<COPYDATASTRUCT const*>(lparam);
        if (!accepted || !data || data->dwData != 0x4F41494D || !data->lpData)
            break;
        std::wstring const payload(static_cast<wchar_t const*>(data->lpData), data->cbData / sizeof(wchar_t));
        auto const split = payload.find(L'\0');
        std::wstring const preedit = payload.substr(0, split);
        std::wstring const committed = split == std::wstring::npos ? std::wstring {} : payload.substr(split + 1);
        {
            std::lock_guard lock { s_windows_lock };
            if (auto* state = state_for(window))
                state->composing = !preedit.empty();
        }
        post_input_method(window, committed, preedit);
        place_candidates(window);
        return TRUE;
    }
    case caret_message:
        place_candidates(window);
        return 0;
    case WM_DESTROY:
        RevokeDragDrop(window);
        break;
    case WM_SIZE: {
        // The shell's holder fits its children to itself; the page lays out at the new size.
        Event event;
        event.type = Event::Type::Resized;
        event.window = reinterpret_cast<std::uint64_t>(window);
        event.width = LOWORD(lparam);
        event.height = HIWORD(lparam);
        post(std::move(event));
        return 0;
    }
    case WM_NCDESTROY: {
        std::lock_guard lock { s_windows_lock };
        s_windows.erase(window);
        break;
    }
    default:
        break;
    }
    return DefWindowProcW(window, message, wparam, lparam);
}

LRESULT CALLBACK control_procedure(HWND window, UINT message, WPARAM wparam, LPARAM lparam)
{
    if (message == call_message) {
        (*reinterpret_cast<std::function<void()> const*>(lparam))();
        return 0;
    }
    return DefWindowProcW(window, message, wparam, lparam);
}

bool is_page_window(HWND window)
{
    std::lock_guard lock { s_windows_lock };
    return s_windows.contains(window);
}

// A key going down, joined with the characters it types, which TranslateMessage queues right behind it.
void handle_key_down(MSG const& message)
{
    if (message.wParam == VK_PROCESSKEY) {
        // The input method takes it; its text comes as characters.
        TranslateMessage(&message);
        DispatchMessageW(&message);
        return;
    }
    TranslateMessage(&message);
    std::wstring typed;
    MSG next {};
    while (PeekMessageW(&next, message.hwnd, WM_CHAR, WM_SYSDEADCHAR, PM_REMOVE)) {
        if (next.message == WM_CHAR)
            typed += static_cast<wchar_t>(next.wParam);
    }
    post_key(message.hwnd, true, message.wParam, message.lParam, typed);
    DispatchMessageW(&message);
}

void thread_main(std::promise<void>* ready)
{
    SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    // Drops from other apps (RegisterDragDrop) need OLE in this thread's apartment.
    OleInitialize(nullptr);
    auto instance = GetModuleHandleW(nullptr);
    WNDCLASSEXW page_class {};
    page_class.cbSize = sizeof(page_class);
    page_class.lpfnWndProc = page_procedure;
    page_class.hInstance = instance;
    page_class.lpszClassName = page_class_name;
    page_class.hCursor = nullptr;
    RegisterClassExW(&page_class);
    WNDCLASSEXW control_class {};
    control_class.cbSize = sizeof(control_class);
    control_class.lpfnWndProc = control_procedure;
    control_class.hInstance = instance;
    control_class.lpszClassName = control_class_name;
    RegisterClassExW(&control_class);
    s_control = CreateWindowExW(0, control_class_name, L"", 0, 0, 0, 0, 0, HWND_MESSAGE, nullptr, instance, nullptr);
    // A window never shown, for the thread's input method: Windows makes a thread's IME window with its first top-level
    // window, and the page windows are children of the shell's. Without one, a Chinese, Japanese or Korean keyboard
    // typed plain letters into pages.
    CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, control_class_name, L"", WS_POPUP, 0, 0, 0, 0, nullptr, nullptr,
        instance, nullptr);
    ready->set_value();

    MSG message {};
    while (GetMessageW(&message, nullptr, 0, 0) > 0) {
        if ((message.message == WM_KEYDOWN || message.message == WM_SYSKEYDOWN) && is_page_window(message.hwnd)) {
            handle_key_down(message);
            continue;
        }
        TranslateMessage(&message);
        DispatchMessageW(&message);
    }
}

bool make_wake_sockets()
{
    auto listener = socket(AF_INET, SOCK_STREAM, IPPROTO_TCP);
    if (listener == INVALID_SOCKET)
        return false;
    sockaddr_in address {};
    address.sin_family = AF_INET;
    address.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    int length = sizeof(address);
    bool made = bind(listener, reinterpret_cast<sockaddr*>(&address), sizeof(address)) == 0
        && listen(listener, 1) == 0
        && getsockname(listener, reinterpret_cast<sockaddr*>(&address), &length) == 0;
    if (made) {
        s_wake_write = socket(AF_INET, SOCK_STREAM, IPPROTO_TCP);
        made = s_wake_write != INVALID_SOCKET && connect(s_wake_write, reinterpret_cast<sockaddr*>(&address), sizeof(address)) == 0;
    }
    if (made) {
        s_wake_read = accept(listener, nullptr, nullptr);
        made = s_wake_read != INVALID_SOCKET;
    }
    closesocket(listener);
    if (!made)
        return false;
    BOOL no_delay = TRUE;
    setsockopt(s_wake_write, IPPROTO_TCP, TCP_NODELAY, reinterpret_cast<char const*>(&no_delay), sizeof(no_delay));
    u_long non_blocking = 1;
    ioctlsocket(s_wake_read, FIONBIO, &non_blocking);
    return true;
}

}

bool open_display()
{
    if (s_control)
        return true;
    // Positions and sizes are the screen's pixels, as the shell's are.
    SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    WSADATA data {};
    if (WSAStartup(MAKEWORD(2, 2), &data) != 0 || !make_wake_sockets())
        return false;
    std::promise<void> ready;
    auto started = ready.get_future();
    s_thread = std::thread(thread_main, &ready);
    s_thread.detach();
    started.wait();
    return s_control != nullptr;
}

int connection_fd()
{
    return s_wake_read == INVALID_SOCKET ? -1 : static_cast<int>(s_wake_read);
}

void screen_size(int& width, int& height)
{
    width = GetSystemMetrics(SM_CXSCREEN);
    height = GetSystemMetrics(SM_CYSCREEN);
}

std::uint64_t create_window(std::uint64_t parent, int width, int height)
{
    if (!parent)
        return 0;
    HWND window = nullptr;
    run_on_thread([&] {
        // It fills the holder, as the holder fits the children it has when it changes size.
        RECT holder {};
        if (GetClientRect(reinterpret_cast<HWND>(parent), &holder) && holder.right > 0 && holder.bottom > 0) {
            width = holder.right;
            height = holder.bottom;
        }
        // Layered, so the window has a surface of its own: the shell's window draws with DirectComposition and
        // has no redirection surface, where a child window's GDI drawing would not show.
        window = CreateWindowExW(WS_EX_NOPARENTNOTIFY | WS_EX_LAYERED, page_class_name, L"",
            WS_CHILD | WS_CLIPSIBLINGS | WS_CLIPCHILDREN, 0, 0, width > 0 ? width : 1, height > 0 ? height : 1,
            reinterpret_cast<HWND>(parent), nullptr, GetModuleHandleW(nullptr), nullptr);
        if (window)
            SetLayeredWindowAttributes(window, 0, 255, LWA_ALPHA);
        if (window) {
            std::lock_guard lock { s_windows_lock };
            auto state = std::make_unique<WindowState>();
            state->cursor = LoadCursorW(nullptr, cursor_resource(IDC_ARROW));
            s_windows[window] = std::move(state);
        }
        if (window) {
            auto* target = new DropTarget(window);
            RegisterDragDrop(window, target);
            target->Release();
        }
    });
    return reinterpret_cast<std::uint64_t>(window);
}

void destroy_window(std::uint64_t window)
{
    if (!window)
        return;
    run_on_thread([&] { DestroyWindow(reinterpret_cast<HWND>(window)); });
}

void set_bounds(std::uint64_t window, int x, int y, int width, int height)
{
    if (!window || width <= 0 || height <= 0)
        return;
    run_on_thread([&] {
        SetWindowPos(reinterpret_cast<HWND>(window), nullptr, x, y, width, height, SWP_NOZORDER | SWP_NOACTIVATE);
    });
}

void set_visible(std::uint64_t window, bool visible)
{
    if (!window)
        return;
    run_on_thread([&] { ShowWindow(reinterpret_cast<HWND>(window), visible ? SW_SHOWNA : SW_HIDE); });
}

void focus(std::uint64_t window)
{
    if (!window)
        return;
    run_on_thread([&] {
        auto handle = reinterpret_cast<HWND>(window);
        if (IsWindowVisible(handle) && GetFocus() != handle)
            SetFocus(handle);
    });
}

bool has_focus(std::uint64_t window)
{
    bool focused = false;
    run_on_thread([&] { focused = window && GetFocus() == reinterpret_cast<HWND>(window); });
    return focused;
}

void paint(std::uint64_t window, std::uint8_t const* pixels, int width, int height, int pitch, std::uint32_t background)
{
    if (!window)
        return;
    auto handle = reinterpret_cast<HWND>(window);
    {
        std::lock_guard lock { s_windows_lock };
        auto* state = state_for(handle);
        if (!state)
            return;
        state->background = background;
        if (pixels && width > 0 && height > 0) {
            auto row = static_cast<size_t>(width) * 4;
            state->pixels.resize(row * static_cast<size_t>(height));
            for (int y = 0; y < height; ++y)
                std::memcpy(state->pixels.data() + row * y, pixels + static_cast<size_t>(pitch) * y, row);
            state->frame_width = width;
            state->frame_height = height;
        } else {
            state->pixels.clear();
            state->frame_width = 0;
            state->frame_height = 0;
        }
    }
    InvalidateRect(handle, nullptr, FALSE);
}

void set_cursor(std::uint64_t window, Cursor cursor)
{
    if (!window)
        return;
    auto shape = IDC_ARROW;
    switch (cursor) {
    case Cursor::Arrow:
    case Cursor::Hidden:
        shape = IDC_ARROW;
        break;
    case Cursor::Hand:
        shape = IDC_HAND;
        break;
    case Cursor::Text:
        shape = IDC_IBEAM;
        break;
    case Cursor::Crosshair:
        shape = IDC_CROSS;
        break;
    case Cursor::Move:
        shape = IDC_SIZEALL;
        break;
    case Cursor::Wait:
        shape = IDC_WAIT;
        break;
    case Cursor::ResizeColumn:
        shape = IDC_SIZEWE;
        break;
    case Cursor::ResizeRow:
        shape = IDC_SIZENS;
        break;
    case Cursor::NotAllowed:
        shape = IDC_NO;
        break;
    case Cursor::Help:
        shape = IDC_HELP;
        break;
    }
    auto handle = reinterpret_cast<HWND>(window);
    auto system_cursor = LoadCursorW(nullptr, cursor_resource(shape));
    {
        std::lock_guard lock { s_windows_lock };
        auto* state = state_for(handle);
        if (!state)
            return;
        state->cursor = system_cursor;
        state->hide_cursor = cursor == Cursor::Hidden;
    }
    // The pointer over the page takes the new shape now, not at its next move.
    run_on_thread([&] {
        POINT point {};
        GetCursorPos(&point);
        if (WindowFromPoint(point) == handle)
            SetCursor(cursor == Cursor::Hidden ? nullptr : system_cursor);
    });
}

void set_text_caret(std::uint64_t window, bool editing, int x, int y, int width, int height)
{
    if (!window)
        return;
    auto handle = reinterpret_cast<HWND>(window);
    {
        std::lock_guard lock { s_windows_lock };
        auto* state = state_for(handle);
        if (!state)
            return;
        state->editing = editing;
        state->caret = { x, y, x + std::max(width, 1), y + std::max(height, 1) };
    }
    if (editing)
        PostMessageW(handle, caret_message, 0, 0);
}

void process_events(std::function<void(Event const&)> const& handler)
{
    if (s_wake_read != INVALID_SOCKET) {
        char buffer[256];
        while (recv(s_wake_read, buffer, sizeof(buffer), 0) > 0) { }
    }
    s_wake_pending = false;
    std::deque<Event> events;
    {
        std::lock_guard lock { s_events_lock };
        events.swap(s_events);
    }
    for (auto const& event : events)
        handler(event);
}

void flush()
{
}

}
