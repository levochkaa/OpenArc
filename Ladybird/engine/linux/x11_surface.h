/*
 * The X11 side of OpenArc's Ladybird host on Linux: one window per page inside the shell's page holder, which shows
 * the frames Ladybird's Compositor presents and takes the page's pointer and keyboard input. Kept apart from
 * Ladybird's headers, whose names (None, Bool, Status …) Xlib's macros would replace. On Windows,
 * windows/win32_surface.cpp implements the same interface with Win32 child windows and reports keys as X would.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#pragma once

#include <cstdint>
#include <functional>
#include <string>
#include <vector>

namespace OpenArcX11 {

struct Event {
    enum class Type {
        MouseMove,
        MouseDown,
        MouseUp,
        Wheel,
        Leave,
        KeyDown,
        KeyUp,
        Focused,
        Unfocused,
        Exposed,
        // Something dragged from another window (XDND): over the window with its addresses known, moving, gone,
        // dropped.
        DragEnter,
        DragMove,
        DragLeave,
        Drop,
        // The window took another size (`width` × `height`) from its parent (Windows: the shell's holder fits its
        // children to itself).
        Resized,
        // The input method's composition (Windows): `text` committed, then `preedit` shown in the page as the marked
        // text (empty: none).
        InputMethod,
    };
    Type type { Type::MouseMove };
    std::uint64_t window { 0 };
    int x { 0 };
    int y { 0 };
    int root_x { 0 };
    int root_y { 0 };
    int width { 0 };
    int height { 0 };
    // 1 left, 2 middle, 3 right, 8 back, 9 forward.
    int button { 0 };
    // X's modifier and button state (ShiftMask, ControlMask, Mod1Mask, Mod4Mask, Button1Mask …).
    unsigned state { 0 };
    int click_count { 0 };
    // Wheel notches: down and right are positive.
    int wheel_x { 0 };
    int wheel_y { 0 };
    // Where the platform reports less than whole notches (Windows): the distance in pixels and in 120ths of a notch,
    // down and right positive, and whether it is a touchpad's continuous scrolling rather than a wheel's steps. Used in
    // place of the notches when not zero.
    double wheel_pixels_x { 0 };
    double wheel_pixels_y { 0 };
    double wheel_ticks_x { 0 };
    double wheel_ticks_y { 0 };
    bool wheel_precise { false };
    // The key's symbol with the modifiers applied, and the one without them (a letter's lower case).
    unsigned keysym { 0 };
    unsigned base_keysym { 0 };
    // The key's X keycode: the evdev code plus 8.
    unsigned keycode { 0 };
    // The text the key types, as one code point (0 for none).
    std::uint32_t code_point { 0 };
    // The text the key typed through the input method (UTF-8), which may be a whole composition committed at once;
    // for InputMethod the committed text, for a drag the plain text dragged (Windows).
    std::string text;
    // The input method's composition still being typed (UTF-8).
    std::string preedit;
    // What is dragged: the addresses of its text/uri-list (files, and on Windows a dragged link).
    std::vector<std::string> uris;
    bool repeat { false };
};

// X's modifier masks, for the side that may not include Xlib.
constexpr unsigned ShiftMask = 1 << 0;
constexpr unsigned ControlMask = 1 << 2;
constexpr unsigned AltMask = 1 << 3;
constexpr unsigned SuperMask = 1 << 6;
// X11 Mod3/Mod5 (e.g. AltGr) select other characters, not shell shortcuts.
constexpr unsigned LayoutModifiers = (1 << 5) | (1 << 7);
constexpr unsigned Button1Mask = 1 << 8;
constexpr unsigned Button2Mask = 1 << 9;
constexpr unsigned Button3Mask = 1 << 10;

// The connection to the display in $DISPLAY; false without one.
bool open_display();
int connection_fd();
// The screen's size in pixels.
void screen_size(int& width, int& height);

// A page window inside `parent` (the shell's page holder), unmapped until shown.
std::uint64_t create_window(std::uint64_t parent, int width, int height);
void destroy_window(std::uint64_t window);
void set_bounds(std::uint64_t window, int x, int y, int width, int height);
void set_visible(std::uint64_t window, bool visible);
// Takes the keyboard for the page window, as a page's own window does when clicked.
void focus(std::uint64_t window);
bool has_focus(std::uint64_t window);
// Shows a frame: `pixels` are 32-bit BGRA rows of `pitch` bytes. The rest of the window shows `background`
// (0xRRGGBB).
void paint(std::uint64_t window, std::uint8_t const* pixels, int width, int height, int pitch, std::uint32_t background);

enum class Cursor {
    Arrow,
    Hand,
    Text,
    Crosshair,
    Move,
    Wait,
    ResizeColumn,
    ResizeRow,
    NotAllowed,
    Help,
    Hidden,
};
void set_cursor(std::uint64_t window, Cursor);
// Where the focused text field's caret is in the window (`editing` false: no text field has the focus), so the input
// method shows its candidates beside it. Windows only; X's input method shows its own window.
void set_text_caret(std::uint64_t window, bool editing, int x, int y, int width, int height);

// Hands every pending event to `handler`.
void process_events(std::function<void(Event const&)> const& handler);
void flush();

}
