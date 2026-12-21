/*
 * SPDX-License-Identifier: BSD-2-Clause
 */

#include "host_keys.h"
#include "x11_surface.h"

#include <AK/Utf8View.h>
#include <LibWebCommon/UIEvents/KeyCode.h>
#include <LibWebCommon/UIEvents/PhysicalKey.h>

#ifdef _WIN32
// Windows reports its keys as X keysyms too (windows/win32_surface.cpp).
#    include "keysyms.h"
#else
#    include <X11/keysym.h>
#    include <xkbcommon/xkbcommon.h>
#endif

namespace OpenArcHost {

using Web::UIEvents::KeyCode;

static KeyCode key_code_for_keysym(unsigned keysym, bool& keypad)
{
    keypad = false;
    if (keysym >= XK_a && keysym <= XK_z)
        return static_cast<KeyCode>(to_underlying(KeyCode::Key_A) + (keysym - XK_a));
    if (keysym >= XK_A && keysym <= XK_Z)
        return static_cast<KeyCode>(to_underlying(KeyCode::Key_A) + (keysym - XK_A));
    if (keysym >= XK_0 && keysym <= XK_9)
        return static_cast<KeyCode>(to_underlying(KeyCode::Key_0) + (keysym - XK_0));
    if (keysym >= XK_KP_0 && keysym <= XK_KP_9) {
        keypad = true;
        return static_cast<KeyCode>(to_underlying(KeyCode::Key_0) + (keysym - XK_KP_0));
    }
    if (keysym >= XK_F1 && keysym <= XK_F12)
        return static_cast<KeyCode>(to_underlying(KeyCode::Key_F1) + (keysym - XK_F1));
    switch (keysym) {
    case XK_BackSpace:
        return KeyCode::Key_Backspace;
    case XK_Tab:
    case XK_ISO_Left_Tab:
        return KeyCode::Key_Tab;
    case XK_Return:
        return KeyCode::Key_Return;
    case XK_KP_Enter:
        keypad = true;
        return KeyCode::Key_Return;
    case XK_Shift_L:
        return KeyCode::Key_LeftShift;
    case XK_Shift_R:
        return KeyCode::Key_RightShift;
    case XK_Control_L:
        return KeyCode::Key_LeftControl;
    case XK_Control_R:
        return KeyCode::Key_RightControl;
    case XK_Alt_L:
        return KeyCode::Key_LeftAlt;
    case XK_Alt_R:
        return KeyCode::Key_RightAlt;
    case XK_ISO_Level3_Shift:
        return KeyCode::Key_AltGr;
    case XK_Super_L:
        return KeyCode::Key_LeftSuper;
    case XK_Super_R:
        return KeyCode::Key_RightSuper;
    case XK_Pause:
        return KeyCode::Key_PauseBreak;
    case XK_Caps_Lock:
        return KeyCode::Key_CapsLock;
    case XK_Escape:
        return KeyCode::Key_Escape;
    case XK_space:
        return KeyCode::Key_Space;
    case XK_Page_Up:
        return KeyCode::Key_PageUp;
    case XK_Page_Down:
        return KeyCode::Key_PageDown;
    case XK_End:
        return KeyCode::Key_End;
    case XK_Home:
        return KeyCode::Key_Home;
    case XK_Left:
        return KeyCode::Key_Left;
    case XK_Up:
        return KeyCode::Key_Up;
    case XK_Right:
        return KeyCode::Key_Right;
    case XK_Down:
        return KeyCode::Key_Down;
    case XK_KP_Page_Up:
        keypad = true;
        return KeyCode::Key_PageUp;
    case XK_KP_Page_Down:
        keypad = true;
        return KeyCode::Key_PageDown;
    case XK_KP_End:
        keypad = true;
        return KeyCode::Key_End;
    case XK_KP_Home:
        keypad = true;
        return KeyCode::Key_Home;
    case XK_KP_Left:
        keypad = true;
        return KeyCode::Key_Left;
    case XK_KP_Up:
        keypad = true;
        return KeyCode::Key_Up;
    case XK_KP_Right:
        keypad = true;
        return KeyCode::Key_Right;
    case XK_KP_Down:
        keypad = true;
        return KeyCode::Key_Down;
    case XK_KP_Delete:
        keypad = true;
        return KeyCode::Key_Delete;
    case XK_KP_Insert:
        keypad = true;
        return KeyCode::Key_Insert;
    case XK_KP_Decimal:
        keypad = true;
        return KeyCode::Key_Period;
    case XK_KP_Add:
        keypad = true;
        return KeyCode::Key_Plus;
    case XK_KP_Subtract:
        keypad = true;
        return KeyCode::Key_Minus;
    case XK_KP_Multiply:
        keypad = true;
        return KeyCode::Key_Asterisk;
    case XK_KP_Divide:
        keypad = true;
        return KeyCode::Key_Slash;
    case XK_Print:
        return KeyCode::Key_PrintScreen;
    case XK_Sys_Req:
        return KeyCode::Key_SysRq;
    case XK_Delete:
        return KeyCode::Key_Delete;
    case XK_Insert:
        return KeyCode::Key_Insert;
    case XK_Num_Lock:
        return KeyCode::Key_NumLock;
    case XK_Scroll_Lock:
        return KeyCode::Key_ScrollLock;
    case XK_Menu:
        return KeyCode::Key_Menu;
    case XK_parenright:
        return KeyCode::Key_RightParen;
    case XK_exclam:
        return KeyCode::Key_ExclamationPoint;
    case XK_at:
        return KeyCode::Key_AtSign;
    case XK_numbersign:
        return KeyCode::Key_Hashtag;
    case XK_dollar:
        return KeyCode::Key_Dollar;
    case XK_percent:
        return KeyCode::Key_Percent;
    case XK_asciicircum:
        return KeyCode::Key_Circumflex;
    case XK_ampersand:
        return KeyCode::Key_Ampersand;
    case XK_asterisk:
        return KeyCode::Key_Asterisk;
    case XK_parenleft:
        return KeyCode::Key_LeftParen;
    case XK_plus:
        return KeyCode::Key_Plus;
    case XK_minus:
        return KeyCode::Key_Minus;
    case XK_slash:
        return KeyCode::Key_Slash;
    case XK_comma:
        return KeyCode::Key_Comma;
    case XK_period:
        return KeyCode::Key_Period;
    case XK_colon:
        return KeyCode::Key_Colon;
    case XK_quotedbl:
        return KeyCode::Key_DoubleQuote;
    case XK_apostrophe:
        return KeyCode::Key_Apostrophe;
    case XK_semicolon:
        return KeyCode::Key_Semicolon;
    case XK_less:
        return KeyCode::Key_LessThan;
    case XK_equal:
        return KeyCode::Key_Equal;
    case XK_greater:
        return KeyCode::Key_GreaterThan;
    case XK_question:
        return KeyCode::Key_QuestionMark;
    case XK_bracketleft:
        return KeyCode::Key_LeftBracket;
    case XK_bracketright:
        return KeyCode::Key_RightBracket;
    case XK_backslash:
        return KeyCode::Key_Backslash;
    case XK_underscore:
        return KeyCode::Key_Underscore;
    case XK_braceleft:
        return KeyCode::Key_LeftBrace;
    case XK_braceright:
        return KeyCode::Key_RightBrace;
    case XK_bar:
        return KeyCode::Key_Pipe;
    case XK_asciitilde:
        return KeyCode::Key_Tilde;
    case XK_grave:
        return KeyCode::Key_Backtick;
    default:
        return KeyCode::Key_Invalid;
    }
}

static Web::UIEvents::KeyModifier modifiers_for_state(unsigned state)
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

Web::KeyEvent key_event(bool down, unsigned keysym, unsigned base_keysym, unsigned keycode, unsigned state, u32 code_point, bool repeat)
{
    auto modifiers = modifiers_for_state(state);
    bool keypad = false;
    auto key = key_code_for_keysym(keysym ? keysym : base_keysym, keypad);
    if (key == KeyCode::Key_Invalid && base_keysym)
        key = key_code_for_keysym(base_keysym, keypad);
    if (key == KeyCode::Key_Invalid && code_point >= 'a' && code_point <= 'z')
        key = static_cast<KeyCode>(to_underlying(KeyCode::Key_A) + (code_point - 'a'));
    if (key == KeyCode::Key_Invalid && code_point >= 'A' && code_point <= 'Z')
        key = static_cast<KeyCode>(to_underlying(KeyCode::Key_A) + (code_point - 'A'));
    if (keypad)
        modifiers = static_cast<Web::UIEvents::KeyModifier>(modifiers | Web::UIEvents::KeyModifier::Mod_Keypad);

    // Control characters (Backspace, Tab, Return, Escape, Delete) type nothing as text; Return types a line break.
    if (key == KeyCode::Key_Return)
        code_point = '\n';
    else if (code_point < 0x20 || code_point == 0x7f)
        code_point = 0;
    if (key == KeyCode::Key_Tab)
        code_point = '\t';
    // A shortcut with Control or Super types nothing.
    bool shortcut = (state & (OpenArcX11::ControlMask | OpenArcX11::SuperMask)) != 0;
    bool should_insert_text = down && code_point != 0 && !shortcut;

    auto type = down ? Web::KeyEvent::Type::KeyDown : Web::KeyEvent::Type::KeyUp;
    Web::KeyEvent event { type, key, modifiers, code_point, repeat, should_insert_text, nullptr };
    if (keycode >= 8)
        event.physical_key = Web::UIEvents::physical_key_from_scan_code(keycode - 8);
    return event;
}

ByteString key_name_for_keysym(unsigned keysym)
{
    if (keysym >= XK_a && keysym <= XK_z)
        return ByteString::formatted("{:c}", static_cast<char>(keysym));
    if (keysym >= XK_A && keysym <= XK_Z)
        return ByteString::formatted("{:c}", static_cast<char>(keysym - XK_A + 'a'));
    if (keysym >= XK_0 && keysym <= XK_9)
        return ByteString::formatted("{:c}", static_cast<char>(keysym));
    if (keysym >= XK_F1 && keysym <= XK_F12)
        return ByteString::formatted("f{}", keysym - XK_F1 + 1);
    switch (keysym) {
    case XK_Tab:
    case XK_ISO_Left_Tab:
        return "tab";
    case XK_Return:
    case XK_KP_Enter:
        return "enter";
    case XK_Escape:
        return "escape";
    case XK_BackSpace:
        return "backspace";
    case XK_Delete:
        return "delete";
    case XK_space:
        return "space";
    case XK_Left:
        return "left";
    case XK_Right:
        return "right";
    case XK_Up:
        return "up";
    case XK_Down:
        return "down";
    case XK_Home:
        return "home";
    case XK_End:
        return "end";
    case XK_Page_Up:
        return "pageup";
    case XK_Page_Down:
        return "pagedown";
    case XK_comma:
        return ",";
    case XK_period:
        return ".";
    case XK_slash:
        return "/";
    case XK_semicolon:
        return ";";
    case XK_apostrophe:
        return "'";
    case XK_bracketleft:
        return "[";
    case XK_bracketright:
        return "]";
    case XK_backslash:
        return "\\";
    case XK_minus:
        return "-";
    case XK_equal:
        return "=";
    case XK_grave:
        return "`";
    default:
        return {};
    }
}

unsigned shell_modifiers(unsigned state)
{
    unsigned modifiers = 0;
    if (state & OpenArcX11::ControlMask)
        modifiers |= 1;
    if (state & OpenArcX11::AltMask)
        modifiers |= 2;
    if (state & OpenArcX11::ShiftMask)
        modifiers |= 4;
    if (state & OpenArcX11::SuperMask)
        modifiers |= 8;
    return modifiers;
}

#ifndef _WIN32
unsigned keysym_for_virtual_key(unsigned key)
{
    if (key >= 'A' && key <= 'Z')
        return XK_a + key - 'A';
    if (key >= '0' && key <= '9')
        return key;
    if (key >= 0x70 && key <= 0x87)
        return XK_F1 + key - 0x70;
    static constexpr struct {
        unsigned key;
        unsigned symbol;
    } keys[] = {
        { 8, XK_BackSpace }, { 9, XK_Tab }, { 13, XK_Return }, { 16, XK_Shift_L }, { 17, XK_Control_L },
        { 18, XK_Alt_L }, { 27, XK_Escape }, { 32, XK_space }, { 33, XK_Page_Up }, { 34, XK_Page_Down },
        { 35, XK_End }, { 36, XK_Home }, { 37, XK_Left }, { 38, XK_Up }, { 39, XK_Right }, { 40, XK_Down },
        { 45, XK_Insert }, { 46, XK_Delete }, { 186, XK_semicolon }, { 187, XK_equal }, { 188, XK_comma },
        { 189, XK_minus }, { 190, XK_period }, { 191, XK_slash }, { 192, XK_grave }, { 219, XK_bracketleft },
        { 220, XK_backslash }, { 221, XK_bracketright }, { 222, XK_apostrophe },
    };
    for (auto const& entry : keys) {
        if (entry.key == key)
            return entry.symbol;
    }
    return 0;
}
#endif

unsigned keysym_for_dom_code(StringView code, StringView key)
{
    if (code.length() == 4 && code.starts_with("Key"sv) && code[3] >= 'A' && code[3] <= 'Z')
        return XK_a + (code[3] - 'A');
    if (code.length() == 6 && code.starts_with("Digit"sv) && code[5] >= '0' && code[5] <= '9')
        return XK_0 + (code[5] - '0');
    struct Name {
        StringView name;
        unsigned keysym;
    };
    static constexpr Name names[] = {
        { "Enter"sv, XK_Return },
        { "Tab"sv, XK_Tab },
        { "Escape"sv, XK_Escape },
        { "Backspace"sv, XK_BackSpace },
        { "Delete"sv, XK_Delete },
        { "Space"sv, XK_space },
        { " "sv, XK_space },
        { "ArrowUp"sv, XK_Up },
        { "ArrowDown"sv, XK_Down },
        { "ArrowLeft"sv, XK_Left },
        { "ArrowRight"sv, XK_Right },
        { "Home"sv, XK_Home },
        { "End"sv, XK_End },
        { "PageUp"sv, XK_Page_Up },
        { "PageDown"sv, XK_Page_Down },
        { "Shift"sv, XK_Shift_L },
        { "ShiftLeft"sv, XK_Shift_L },
        { "Control"sv, XK_Control_L },
        { "ControlLeft"sv, XK_Control_L },
        { "Alt"sv, XK_Alt_L },
        { "AltLeft"sv, XK_Alt_L },
        { "Meta"sv, XK_Super_L },
        { "MetaLeft"sv, XK_Super_L },
    };
    for (auto const& name : names) {
        if (code == name.name || key == name.name)
            return name.keysym;
    }
    if (Utf8View { key }.length() == 1) {
        auto code_point = *Utf8View { key }.begin();
#ifdef _WIN32
        return keysym_for_code_point(code_point);
#else
        return xkb_utf32_to_keysym(code_point);
#endif
    }
    return 0;
}

}
