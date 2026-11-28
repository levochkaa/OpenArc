/*
 * Copyright (c) 2023, Tim Flynn <trflynn89@serenityos.org>
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#include <AK/ByteString.h>
#include <LibCore/Resource.h>
#include <LibGfx/Palette.h>
#include <LibGfx/SystemTheme.h>
#include <AK/Math.h>
#include <LibWebCommon/CSS/PreferredColorScheme.h>

#import <Cocoa/Cocoa.h>
#import <Interface/Palette.h>
#import <Utilities/Conversions.h>

namespace Ladybird {

bool is_using_dark_system_theme()
{
    auto* appearance = [NSApp effectiveAppearance];

    auto* matched_appearance = [appearance bestMatchFromAppearancesWithNames:@[
        NSAppearanceNameAqua,
        NSAppearanceNameDarkAqua,
    ]];

    return [matched_appearance isEqualToString:NSAppearanceNameDarkAqua];
}

static Optional<Gfx::Color> color_in_appearance(NSColor* color, Web::CSS::PreferredColorScheme color_scheme)
{
    __block Optional<Gfx::Color> result;
    auto* appearance = [NSAppearance appearanceNamed:color_scheme == Web::CSS::PreferredColorScheme::Dark ? NSAppearanceNameDarkAqua : NSAppearanceNameAqua];
    [appearance performAsCurrentDrawingAppearance:^{
        auto* srgb_color = [color colorUsingColorSpace:[NSColorSpace sRGBColorSpace]];
        if (!srgb_color)
            return;
        auto channel = [](CGFloat value) { return static_cast<u8>(clamp(AK::round(value * 255), 0, 255)); };
        result = Gfx::Color(channel(srgb_color.redComponent), channel(srgb_color.greenComponent), channel(srgb_color.blueComponent),
            channel(srgb_color.alphaComponent));
    }];
    return result;
}

// NB: The system's text selection color follows the user's highlight color. LibWeb makes it translucent.
static Gfx::Color selection_color(Web::CSS::PreferredColorScheme color_scheme)
{
    return color_in_appearance([NSColor selectedTextBackgroundColor], color_scheme).value_or(Gfx::Color(128, 188, 254, 153));
}

Core::AnonymousBuffer create_system_palette()
{
    auto is_dark = is_using_dark_system_theme();

    auto theme_file = is_dark ? "Dark"sv : "Default"sv;
    auto theme_ini = MUST(Core::Resource::load_from_uri(MUST(String::formatted("resource://themes/{}.ini", theme_file))));
    auto theme = Gfx::load_system_theme(theme_ini->filesystem_path().to_byte_string()).release_value_but_fixme_should_propagate_errors();

    auto palette_impl = Gfx::PaletteImpl::create_with_anonymous_buffer(theme);
    auto palette = Gfx::Palette(move(palette_impl));
    palette.set_flag(Gfx::FlagRole::IsDark, is_dark);
    palette.set_color(Gfx::ColorRole::Accent, ns_color_to_gfx_color([NSColor controlAccentColor]));
    palette.set_color(Gfx::ColorRole::Selection, selection_color(is_dark ? Web::CSS::PreferredColorScheme::Dark : Web::CSS::PreferredColorScheme::Light));
    palette.set_color(Gfx::ColorRole::LightSelection, selection_color(Web::CSS::PreferredColorScheme::Light));
    palette.set_color(Gfx::ColorRole::DarkSelection, selection_color(Web::CSS::PreferredColorScheme::Dark));
    palette.set_color(Gfx::ColorRole::InactiveSelection, Gfx::Color(183, 183, 183, 153));
    // FIXME: There are more system colors we currently don't use (https://developer.apple.com/documentation/appkit/nscolor/3000782-controlaccentcolor?language=objc)

    return theme;
}

}
