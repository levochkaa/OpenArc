/*
 * SPDX-License-Identifier: BSD-2-Clause
 */

#include "x11_surface.h"

#include <X11/XKBlib.h>
#include <X11/Xatom.h>
#include <X11/Xlib.h>
#include <X11/Xproto.h>
#include <X11/Xutil.h>
#include <X11/cursorfont.h>
#include <xkbcommon/xkbcommon.h>

#include <chrono>
#include <clocale>
#include <cstdlib>
#include <cstring>
#include <map>
#include <set>

namespace OpenArcX11 {

static Display* s_display = nullptr;

struct WindowState {
    GC gc { nullptr };
    unsigned long cursor { 0 };
    int width { 0 };
    int height { 0 };
    // The input method's context: typed text comes through it, compositions committed whole.
    XIC ic { nullptr };
};
static XIM s_im = nullptr;

// XDND: a drag from another window over one of ours.
struct Drag {
    Window window { 0 };
    Window source { 0 };
    int x { 0 };
    int y { 0 };
    int root_x { 0 };
    int root_y { 0 };
    bool entered { false };
    bool have_data { false };
    bool dropped { false };
    std::vector<std::string> uris;
};
static Drag s_drag;
static Atom s_xdnd_aware, s_xdnd_enter, s_xdnd_position, s_xdnd_status, s_xdnd_leave, s_xdnd_drop, s_xdnd_finished,
    s_xdnd_selection, s_xdnd_action_copy, s_uri_list, s_drag_property;
static std::map<Window, WindowState> s_windows;
static std::set<unsigned> s_keys_down;

// Clicks within this time and distance of the last count as one multiple click.
struct LastClick {
    Window window { 0 };
    int button { 0 };
    int x { 0 };
    int y { 0 };
    std::chrono::steady_clock::time_point at {};
    int count { 0 };
};
static LastClick s_last_click;

static XErrorHandler s_previous_error_handler;

static int handle_x_error(Display* display, XErrorEvent* error)
{
    // The server can remove our window with its parent, before a queued paint or destroy.
    // During a move the window can also become unviewable just before XSetInputFocus.
    if (display == s_display) {
        if ((error->error_code == BadWindow || error->error_code == BadDrawable) && s_windows.contains(error->resourceid))
            return 0;
        if (error->error_code == BadMatch && error->request_code == X_SetInputFocus)
            return 0;
    }
    return s_previous_error_handler(display, error);
}

bool open_display()
{
    if (s_display)
        return true;
    s_display = XOpenDisplay(nullptr);
    if (!s_display)
        return false;
    s_previous_error_handler = XSetErrorHandler(handle_x_error);
    // Held keys repeat as presses alone, so a press of a key already down is a repeat.
    XkbSetDetectableAutoRepeat(s_display, True, nullptr);
    // The input method in $XMODIFIERS (ibus, fcitx), as the shell's own fields take it.
    std::setlocale(LC_CTYPE, "");
    if (XSupportsLocale())
        XSetLocaleModifiers("");
    s_im = XOpenIM(s_display, nullptr, nullptr, nullptr);
    s_xdnd_aware = XInternAtom(s_display, "XdndAware", False);
    s_xdnd_enter = XInternAtom(s_display, "XdndEnter", False);
    s_xdnd_position = XInternAtom(s_display, "XdndPosition", False);
    s_xdnd_status = XInternAtom(s_display, "XdndStatus", False);
    s_xdnd_leave = XInternAtom(s_display, "XdndLeave", False);
    s_xdnd_drop = XInternAtom(s_display, "XdndDrop", False);
    s_xdnd_finished = XInternAtom(s_display, "XdndFinished", False);
    s_xdnd_selection = XInternAtom(s_display, "XdndSelection", False);
    s_xdnd_action_copy = XInternAtom(s_display, "XdndActionCopy", False);
    s_uri_list = XInternAtom(s_display, "text/uri-list", False);
    s_drag_property = XInternAtom(s_display, "OPENARC_LADYBIRD_DRAG", False);
    return true;
}

int connection_fd()
{
    return s_display ? ConnectionNumber(s_display) : -1;
}

void screen_size(int& width, int& height)
{
    width = s_display ? DisplayWidth(s_display, DefaultScreen(s_display)) : 0;
    height = s_display ? DisplayHeight(s_display, DefaultScreen(s_display)) : 0;
}

std::uint64_t create_window(std::uint64_t parent, int width, int height)
{
    if (!s_display || !parent)
        return 0;
    XSetWindowAttributes attributes {};
    // The frame paints every pixel; X clears nothing first, so a resize does not flash.
    attributes.background_pixmap = 0;
    attributes.bit_gravity = NorthWestGravity;
    attributes.event_mask = ExposureMask | ButtonPressMask | ButtonReleaseMask | PointerMotionMask | KeyPressMask
        | KeyReleaseMask | FocusChangeMask | LeaveWindowMask | EnterWindowMask;
    auto window = XCreateWindow(s_display, static_cast<Window>(parent), 0, 0, width > 0 ? width : 1,
        height > 0 ? height : 1, 0, CopyFromParent, InputOutput, CopyFromParent,
        CWBackPixmap | CWBitGravity | CWEventMask, &attributes);
    if (!window)
        return 0;
    WindowState state;
    state.gc = XCreateGC(s_display, window, 0, nullptr);
    if (s_im) {
        state.ic = XCreateIC(s_im, XNInputStyle, XIMPreeditNothing | XIMStatusNothing, XNClientWindow, window,
            XNFocusWindow, window, nullptr);
        if (state.ic) {
            long filter = 0;
            XGetICValues(state.ic, XNFilterEvents, &filter, nullptr);
            XSelectInput(s_display, window, attributes.event_mask | filter);
        }
    }
    // Files and addresses dragged from other windows (XDND version 5).
    Atom version = 5;
    XChangeProperty(s_display, window, s_xdnd_aware, XA_ATOM, 32, PropModeReplace, reinterpret_cast<unsigned char*>(&version), 1);
    state.width = width;
    state.height = height;
    s_windows[window] = state;
    XFlush(s_display);
    return window;
}

void destroy_window(std::uint64_t window)
{
    if (!s_display || !window)
        return;
    auto it = s_windows.find(static_cast<Window>(window));
    if (it != s_windows.end()) {
        if (it->second.gc)
            XFreeGC(s_display, it->second.gc);
        if (it->second.cursor)
            XFreeCursor(s_display, it->second.cursor);
        if (it->second.ic)
            XDestroyIC(it->second.ic);
    }
    XDestroyWindow(s_display, static_cast<Window>(window));
    // The shell destroys the parent on its own connection once it hears of this: the server must be done here first.
    XSync(s_display, False);
    s_windows.erase(static_cast<Window>(window));
}

void set_bounds(std::uint64_t window, int x, int y, int width, int height)
{
    if (!s_display || !window || width <= 0 || height <= 0)
        return;
    XMoveResizeWindow(s_display, static_cast<Window>(window), x, y, width, height);
    auto it = s_windows.find(static_cast<Window>(window));
    if (it != s_windows.end()) {
        it->second.width = width;
        it->second.height = height;
    }
    XFlush(s_display);
}

void set_visible(std::uint64_t window, bool visible)
{
    if (!s_display || !window)
        return;
    if (visible)
        XMapWindow(s_display, static_cast<Window>(window));
    else
        XUnmapWindow(s_display, static_cast<Window>(window));
    XFlush(s_display);
}

void focus(std::uint64_t window)
{
    if (!s_display || !window)
        return;
    XWindowAttributes attributes {};
    if (!XGetWindowAttributes(s_display, static_cast<Window>(window), &attributes) || attributes.map_state != IsViewable)
        return;
    XSetInputFocus(s_display, static_cast<Window>(window), RevertToParent, CurrentTime);
    XFlush(s_display);
}

bool has_focus(std::uint64_t window)
{
    if (!s_display || !window)
        return false;
    Window focused = 0;
    int revert = 0;
    XGetInputFocus(s_display, &focused, &revert);
    return focused == static_cast<Window>(window);
}

void paint(std::uint64_t window, std::uint8_t const* pixels, int width, int height, int pitch, std::uint32_t background)
{
    if (!s_display || !window)
        return;
    auto it = s_windows.find(static_cast<Window>(window));
    if (it == s_windows.end())
        return;
    auto& state = it->second;
    auto* visual = DefaultVisual(s_display, DefaultScreen(s_display));
    auto depth = DefaultDepth(s_display, DefaultScreen(s_display));
    if (pixels && width > 0 && height > 0) {
        // BGRA rows are what a 24- or 32-bit TrueColor ZPixmap holds on a little-endian machine.
        auto* image = XCreateImage(s_display, visual, depth, ZPixmap, 0, reinterpret_cast<char*>(const_cast<std::uint8_t*>(pixels)),
            width, height, 32, pitch);
        if (image) {
            XPutImage(s_display, static_cast<Window>(window), state.gc, image, 0, 0, 0, 0, width, height);
            image->data = nullptr;
            XDestroyImage(image);
        }
    }
    // What the frame does not cover yet (a window grown before the next frame) shows the page's background.
    XSetForeground(s_display, state.gc, background);
    if (state.width > width)
        XFillRectangle(s_display, static_cast<Window>(window), state.gc, width, 0, state.width - width, state.height);
    if (state.height > height)
        XFillRectangle(s_display, static_cast<Window>(window), state.gc, 0, height, width, state.height - height);
    XFlush(s_display);
}

void set_cursor(std::uint64_t window, Cursor cursor)
{
    if (!s_display || !window)
        return;
    auto it = s_windows.find(static_cast<Window>(window));
    if (it == s_windows.end())
        return;
    unsigned long x_cursor = 0;
    if (cursor == Cursor::Hidden) {
        static unsigned long blank = 0;
        if (!blank) {
            char data = 0;
            XColor color {};
            auto pixmap = XCreateBitmapFromData(s_display, static_cast<Window>(window), &data, 1, 1);
            blank = XCreatePixmapCursor(s_display, pixmap, pixmap, &color, &color, 0, 0);
            XFreePixmap(s_display, pixmap);
        }
        XDefineCursor(s_display, static_cast<Window>(window), blank);
        XFlush(s_display);
        return;
    }
    unsigned shape = XC_left_ptr;
    switch (cursor) {
    case Cursor::Arrow:
        shape = XC_left_ptr;
        break;
    case Cursor::Hand:
        shape = XC_hand2;
        break;
    case Cursor::Text:
        shape = XC_xterm;
        break;
    case Cursor::Crosshair:
        shape = XC_crosshair;
        break;
    case Cursor::Move:
        shape = XC_fleur;
        break;
    case Cursor::Wait:
        shape = XC_watch;
        break;
    case Cursor::ResizeColumn:
        shape = XC_sb_h_double_arrow;
        break;
    case Cursor::ResizeRow:
        shape = XC_sb_v_double_arrow;
        break;
    case Cursor::NotAllowed:
        shape = XC_X_cursor;
        break;
    case Cursor::Help:
        shape = XC_question_arrow;
        break;
    case Cursor::Hidden:
        break;
    }
    x_cursor = XCreateFontCursor(s_display, shape);
    XDefineCursor(s_display, static_cast<Window>(window), x_cursor);
    if (it->second.cursor)
        XFreeCursor(s_display, it->second.cursor);
    it->second.cursor = x_cursor;
    XFlush(s_display);
}

static int click_count_for(Window window, int button, int x, int y)
{
    auto now = std::chrono::steady_clock::now();
    auto close_in_time = now - s_last_click.at < std::chrono::milliseconds(500);
    auto close_by = std::abs(x - s_last_click.x) <= 4 && std::abs(y - s_last_click.y) <= 4;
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

static void send_client_message(Window target, Atom type, long a, long b, long c, long d, long e)
{
    XEvent message {};
    message.xclient.type = ClientMessage;
    message.xclient.display = s_display;
    message.xclient.window = target;
    message.xclient.message_type = type;
    message.xclient.format = 32;
    message.xclient.data.l[0] = a;
    message.xclient.data.l[1] = b;
    message.xclient.data.l[2] = c;
    message.xclient.data.l[3] = d;
    message.xclient.data.l[4] = e;
    XSendEvent(s_display, target, False, NoEventMask, &message);
}

static void fill_drag_event(Event& event, Event::Type type)
{
    event.type = type;
    event.window = s_drag.window;
    event.x = s_drag.x;
    event.y = s_drag.y;
    event.root_x = s_drag.root_x;
    event.root_y = s_drag.root_y;
    event.uris = s_drag.uris;
}

static void finish_drop()
{
    send_client_message(s_drag.source, s_xdnd_finished, static_cast<long>(s_drag.window), 1, static_cast<long>(s_xdnd_action_copy), 0, 0);
    s_drag = {};
}

// XDND's messages and the dragged addresses: true with `event` set when the page has something to hear.
static bool handle_drag(XEvent const& x_event, Event& event)
{
    auto window = x_event.xany.window;
    if (x_event.type == SelectionNotify) {
        if (window != s_drag.window || x_event.xselection.property == 0)
            return false;
        Atom type = 0;
        int format = 0;
        unsigned long count = 0;
        unsigned long remaining = 0;
        unsigned char* data = nullptr;
        if (XGetWindowProperty(s_display, window, s_drag_property, 0, 1 << 20, True, AnyPropertyType, &type, &format,
                &count, &remaining, &data) == Success && data) {
            std::string list(reinterpret_cast<char*>(data), count);
            XFree(data);
            size_t start = 0;
            while (start < list.size()) {
                auto end = list.find('\n', start);
                if (end == std::string::npos)
                    end = list.size();
                auto line = list.substr(start, end - start);
                if (!line.empty() && line.back() == '\r')
                    line.pop_back();
                if (!line.empty() && line[0] != '#')
                    s_drag.uris.push_back(line);
                start = end + 1;
            }
        }
        s_drag.have_data = true;
        if (s_drag.dropped) {
            fill_drag_event(event, Event::Type::Drop);
            finish_drop();
            return true;
        }
        s_drag.entered = true;
        fill_drag_event(event, Event::Type::DragEnter);
        return true;
    }
    auto const& message = x_event.xclient;
    if (message.message_type == s_xdnd_enter) {
        s_drag = {};
        s_drag.window = window;
        s_drag.source = static_cast<Window>(message.data.l[0]);
        // The addresses arrive later, once the source has answered.
        XConvertSelection(s_display, s_xdnd_selection, s_uri_list, s_drag_property, window, CurrentTime);
        return false;
    }
    if (message.message_type == s_xdnd_position && window == s_drag.window) {
        s_drag.root_x = static_cast<int>((message.data.l[2] >> 16) & 0xffff);
        s_drag.root_y = static_cast<int>(message.data.l[2] & 0xffff);
        Window child = 0;
        XTranslateCoordinates(s_display, DefaultRootWindow(s_display), window, s_drag.root_x, s_drag.root_y, &s_drag.x, &s_drag.y, &child);
        send_client_message(s_drag.source, s_xdnd_status, static_cast<long>(window), 1, 0, 0, static_cast<long>(s_xdnd_action_copy));
        if (!s_drag.entered)
            return false;
        fill_drag_event(event, Event::Type::DragMove);
        return true;
    }
    if (message.message_type == s_xdnd_leave && window == s_drag.window) {
        auto entered = s_drag.entered;
        fill_drag_event(event, Event::Type::DragLeave);
        s_drag = {};
        return entered;
    }
    if (message.message_type == s_xdnd_drop && window == s_drag.window) {
        if (!s_drag.have_data) {
            s_drag.dropped = true;
            return false;
        }
        fill_drag_event(event, Event::Type::Drop);
        finish_drop();
        return true;
    }
    return false;
}

void process_events(std::function<void(Event const&)> const& handler)
{
    if (!s_display)
        return;
    while (XPending(s_display) > 0) {
        XEvent x_event {};
        XNextEvent(s_display, &x_event);
        // The input method takes the keys of a composition.
        if (XFilterEvent(&x_event, 0))
            continue;
        if (s_windows.find(x_event.xany.window) == s_windows.end())
            continue;
        if (x_event.type == ClientMessage || x_event.type == SelectionNotify) {
            Event drag;
            if (handle_drag(x_event, drag))
                handler(drag);
            continue;
        }
        Event event;
        event.window = x_event.xany.window;
        switch (x_event.type) {
        case MotionNotify:
            // Only the latest of a run of moves matters.
            while (XCheckTypedWindowEvent(s_display, x_event.xany.window, MotionNotify, &x_event)) { }
            event.type = Event::Type::MouseMove;
            event.x = x_event.xmotion.x;
            event.y = x_event.xmotion.y;
            event.root_x = x_event.xmotion.x_root;
            event.root_y = x_event.xmotion.y_root;
            event.state = x_event.xmotion.state;
            break;
        case ButtonPress:
        case ButtonRelease: {
            auto button = static_cast<int>(x_event.xbutton.button);
            event.x = x_event.xbutton.x;
            event.y = x_event.xbutton.y;
            event.root_x = x_event.xbutton.x_root;
            event.root_y = x_event.xbutton.y_root;
            event.state = x_event.xbutton.state;
            if (button >= 4 && button <= 7) {
                if (x_event.type == ButtonRelease)
                    continue;
                event.type = Event::Type::Wheel;
                event.wheel_y = button == 4 ? -1 : button == 5 ? 1 : 0;
                event.wheel_x = button == 6 ? -1 : button == 7 ? 1 : 0;
                // Shift turns the wheel sideways.
                if ((event.state & ShiftMask) && event.wheel_x == 0) {
                    event.wheel_x = event.wheel_y;
                    event.wheel_y = 0;
                }
                break;
            }
            event.type = x_event.type == ButtonPress ? Event::Type::MouseDown : Event::Type::MouseUp;
            event.button = button;
            if (x_event.type == ButtonPress)
                event.click_count = click_count_for(x_event.xany.window, button, event.x, event.y);
            else
                event.click_count = s_last_click.count;
            break;
        }
        case LeaveNotify:
            event.type = Event::Type::Leave;
            break;
        case KeyPress:
        case KeyRelease: {
            char text[256] {};
            KeySym keysym = 0;
            auto* ic = s_windows[x_event.xany.window].ic;
            if (x_event.type == KeyPress && ic) {
                Status status = 0;
                auto length = Xutf8LookupString(ic, &x_event.xkey, text, sizeof(text) - 1, &keysym, &status);
                if (status == XLookupChars || status == XLookupBoth)
                    event.text.assign(text, length > 0 ? length : 0);
                if (status != XLookupKeySym && status != XLookupBoth)
                    keysym = 0;
            } else {
                XLookupString(&x_event.xkey, text, sizeof(text) - 1, &keysym, nullptr);
            }
            event.type = x_event.type == KeyPress ? Event::Type::KeyDown : Event::Type::KeyUp;
            event.keysym = static_cast<unsigned>(keysym);
            event.base_keysym = static_cast<unsigned>(XLookupKeysym(&x_event.xkey, 0));
            event.keycode = x_event.xkey.keycode;
            event.state = x_event.xkey.state;
            event.x = x_event.xkey.x;
            event.y = x_event.xkey.y;
            event.code_point = xkb_keysym_to_utf32(static_cast<xkb_keysym_t>(keysym));
            if (x_event.type == KeyPress) {
                event.repeat = s_keys_down.count(event.keycode) > 0;
                s_keys_down.insert(event.keycode);
            } else {
                s_keys_down.erase(event.keycode);
            }
            break;
        }
        case FocusIn:
            if (x_event.xfocus.detail == NotifyPointer)
                continue;
            if (auto* ic = s_windows[x_event.xany.window].ic)
                XSetICFocus(ic);
            event.type = Event::Type::Focused;
            break;
        case FocusOut:
            if (x_event.xfocus.detail == NotifyPointer)
                continue;
            s_keys_down.clear();
            if (auto* ic = s_windows[x_event.xany.window].ic)
                XUnsetICFocus(ic);
            event.type = Event::Type::Unfocused;
            break;
        case Expose:
            if (x_event.xexpose.count > 0)
                continue;
            event.type = Event::Type::Exposed;
            break;
        default:
            continue;
        }
        handler(event);
    }
}

void set_text_caret(std::uint64_t, bool, int, int, int, int)
{
    // XIM's input method shows its composition and candidates in a window of its own (XIMPreeditNothing).
}

void flush()
{
    if (s_display)
        XFlush(s_display);
}

}
