/*
 * SPDX-License-Identifier: BSD-2-Clause
 */

#include "x11_surface.h"

#include <X11/XKBlib.h>
#include <X11/Xlib.h>
#include <X11/Xutil.h>
#include <X11/cursorfont.h>
#include <xkbcommon/xkbcommon.h>

#include <chrono>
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
};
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

bool open_display()
{
    if (s_display)
        return true;
    s_display = XOpenDisplay(nullptr);
    if (!s_display)
        return false;
    // Held keys repeat as presses alone, so a press of a key already down is a repeat.
    XkbSetDetectableAutoRepeat(s_display, True, nullptr);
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
        s_windows.erase(it);
    }
    XDestroyWindow(s_display, static_cast<Window>(window));
    XFlush(s_display);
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

void process_events(std::function<void(Event const&)> const& handler)
{
    if (!s_display)
        return;
    while (XPending(s_display) > 0) {
        XEvent x_event {};
        XNextEvent(s_display, &x_event);
        if (s_windows.find(x_event.xany.window) == s_windows.end())
            continue;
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
            char text[32] {};
            KeySym keysym = 0;
            XLookupString(&x_event.xkey, text, sizeof(text) - 1, &keysym, nullptr);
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
            event.type = Event::Type::Focused;
            break;
        case FocusOut:
            if (x_event.xfocus.detail == NotifyPointer)
                continue;
            s_keys_down.clear();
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

void flush()
{
    if (s_display)
        XFlush(s_display);
}

}
