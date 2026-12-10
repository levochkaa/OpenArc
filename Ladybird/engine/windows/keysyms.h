/*
 * The X keysyms the host's key handling (linux/host_keys.cpp) names, for Windows, which has no X11 headers: the
 * Windows surface (win32_surface.cpp) reports each key as the keysym X would, so both share one key mapping. Values
 * from X11's keysymdef.h.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#pragma once

#define XK_0 0x0030
#define XK_9 0x0039
#define XK_a 0x0061
#define XK_A 0x0041
#define XK_Alt_L 0xffe9
#define XK_Alt_R 0xffea
#define XK_ampersand 0x0026
#define XK_apostrophe 0x0027
#define XK_asciicircum 0x005e
#define XK_asciitilde 0x007e
#define XK_asterisk 0x002a
#define XK_at 0x0040
#define XK_backslash 0x005c
#define XK_BackSpace 0xff08
#define XK_bar 0x007c
#define XK_braceleft 0x007b
#define XK_braceright 0x007d
#define XK_bracketleft 0x005b
#define XK_bracketright 0x005d
#define XK_Caps_Lock 0xffe5
#define XK_colon 0x003a
#define XK_comma 0x002c
#define XK_Control_L 0xffe3
#define XK_Control_R 0xffe4
#define XK_Delete 0xffff
#define XK_dollar 0x0024
#define XK_Down 0xff54
#define XK_End 0xff57
#define XK_equal 0x003d
#define XK_Escape 0xff1b
#define XK_exclam 0x0021
#define XK_F1 0xffbe
#define XK_F12 0xffc9
#define XK_grave 0x0060
#define XK_greater 0x003e
#define XK_Home 0xff50
#define XK_Insert 0xff63
#define XK_ISO_Left_Tab 0xfe20
#define XK_ISO_Level3_Shift 0xfe03
#define XK_KP_0 0xffb0
#define XK_KP_9 0xffb9
#define XK_KP_Add 0xffab
#define XK_KP_Decimal 0xffae
#define XK_KP_Delete 0xff9f
#define XK_KP_Divide 0xffaf
#define XK_KP_Down 0xff99
#define XK_KP_End 0xff9c
#define XK_KP_Enter 0xff8d
#define XK_KP_Home 0xff95
#define XK_KP_Insert 0xff9e
#define XK_KP_Left 0xff96
#define XK_KP_Multiply 0xffaa
#define XK_KP_Page_Down 0xff9b
#define XK_KP_Page_Up 0xff9a
#define XK_KP_Right 0xff98
#define XK_KP_Subtract 0xffad
#define XK_KP_Up 0xff97
#define XK_Left 0xff51
#define XK_less 0x003c
#define XK_Menu 0xff67
#define XK_minus 0x002d
#define XK_Num_Lock 0xff7f
#define XK_numbersign 0x0023
#define XK_Page_Down 0xff56
#define XK_Page_Up 0xff55
#define XK_parenleft 0x0028
#define XK_parenright 0x0029
#define XK_Pause 0xff13
#define XK_percent 0x0025
#define XK_period 0x002e
#define XK_plus 0x002b
#define XK_Print 0xff61
#define XK_question 0x003f
#define XK_quotedbl 0x0022
#define XK_Return 0xff0d
#define XK_Right 0xff53
#define XK_Scroll_Lock 0xff14
#define XK_semicolon 0x003b
#define XK_Shift_L 0xffe1
#define XK_Shift_R 0xffe2
#define XK_slash 0x002f
#define XK_space 0x0020
#define XK_Super_L 0xffeb
#define XK_Super_R 0xffec
#define XK_Sys_Req 0xff15
#define XK_Tab 0xff09
#define XK_underscore 0x005f
#define XK_Up 0xff52
#define XK_z 0x007a
#define XK_Z 0x005a

// A code point's keysym: Latin-1 keeps its value, the rest of Unicode is 0x01000000 above it, as xkbcommon's
// xkb_utf32_to_keysym gives for characters without a legacy keysym.
inline unsigned keysym_for_code_point(unsigned code_point)
{
    if ((code_point >= 0x20 && code_point <= 0x7e) || (code_point >= 0xa0 && code_point <= 0xff))
        return code_point;
    if (code_point == 0)
        return 0;
    return 0x01000000 | code_point;
}
