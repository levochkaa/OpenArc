/*
 * Keys of the page's X11 window as Ladybird's key events, and as the shell names its shortcuts.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#pragma once

#include <AK/ByteString.h>
#include <AK/StringView.h>
#include <LibWebCommon/Page/InputEvent.h>

namespace OpenArcHost {

// A key going down or up: `keysym` with the modifiers applied, `base_keysym` without them, `keycode` X's (the evdev
// code plus 8, 0 when unknown), `state` X's modifier state, `code_point` the text it types (0 for none).
Web::KeyEvent key_event(bool down, unsigned keysym, unsigned base_keysym, unsigned keycode, unsigned state, u32 code_point, bool repeat);

// The key as GPUI names it in a keystroke ("t", "tab", "f5", "left" …); empty for keys the shell never reserves.
ByteString key_name_for_keysym(unsigned keysym);

// X's modifier state as the shell's bits: 1 Control, 2 Alt, 4 Shift, 8 Super.
unsigned shell_modifiers(unsigned state);

// The keysym of a DevTools key event's `code` ("KeyA", "Enter" …), else of its `key`.
unsigned keysym_for_dom_code(StringView code, StringView key);

#ifndef _WIN32
// The virtual key sent by the GPUI page surface, without modifiers.
unsigned keysym_for_virtual_key(unsigned key);
#endif

}
