/*
 * Copyright (c) 2023-2026, Tim Flynn <trflynn89@ladybird.org>
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#include <Interface/LadybirdWebViewBridge.h>
#include <LibGfx/Rect.h>
#include <LibWebView/Application.h>

#import <Interface/Palette.h>

namespace Ladybird {

template<typename T>
static T scale_for_device(T size, double device_pixel_ratio)
{
    return size.template to_type<double>().scaled(device_pixel_ratio).template to_type<int>();
}

NonnullOwnPtr<WebViewBridge> WebViewBridge::create(InitialState initial_state)
{
    return adopt_own(*new WebViewBridge(move(initial_state)));
}

WebViewBridge::WebViewBridge(InitialState initial_state)
    : WebView::ViewImplementation(initial_state.is_private)
    , m_system_theme(create_system_palette())
    , m_screen_rects(move(initial_state.screen_rects))
{
    m_device_pixel_ratio = initial_state.device_pixel_ratio;
    m_maximum_frames_per_second = initial_state.maximum_frames_per_second;
    m_display_id = initial_state.display_id;
    set_page_background_color_to_system_canvas(is_using_dark_system_theme());
}

WebViewBridge::~WebViewBridge() = default;

void WebViewBridge::initialize(Optional<WebView::CanonicalTraversable&> traversable)
{
    MUST(initialize_tab(Web::HTML::VisibilityState::Hidden, traversable));
}

WebViewBridge::InitialState WebViewBridge::initial_state_for_related_view() const
{
    return {
        .is_private = is_private(),
        .device_pixel_ratio = device_pixel_ratio(),
        .maximum_frames_per_second = maximum_frames_per_second(),
        .display_id = display_id(),
        .screen_rects = m_screen_rects,
    };
}

void WebViewBridge::set_device_pixel_ratio(double device_pixel_ratio)
{
    m_device_pixel_ratio = device_pixel_ratio;
}

void WebViewBridge::set_viewport_rect(Gfx::IntRect viewport_rect)
{
    m_viewport_size = scale_for_device(viewport_rect.size(), device_pixel_ratio());
    handle_resize();
}

void WebViewBridge::set_screen_rects(ScreenRects screen_rects)
{
    m_screen_rects = move(screen_rects);
    update_screen_rects();
}

void WebViewBridge::update_palette()
{
    set_page_background_color_to_system_canvas(is_using_dark_system_theme());
    m_system_theme = create_system_palette();
    update_system_theme(m_system_theme);
}

void WebViewBridge::enqueue_input_event(Web::MouseEvent event)
{
    event.position = to_content_position(event.position.to_type<int>()).to_type<Web::DevicePixels>();
    event.screen_position = to_content_position(event.screen_position.to_type<int>()).to_type<Web::DevicePixels>();
    ViewImplementation::enqueue_input_event(move(event));
}

void WebViewBridge::enqueue_input_event(Web::DragEvent event)
{
    event.position = to_content_position(event.position.to_type<int>()).to_type<Web::DevicePixels>();
    event.screen_position = to_content_position(event.screen_position.to_type<int>()).to_type<Web::DevicePixels>();
    ViewImplementation::enqueue_input_event(move(event));
}

void WebViewBridge::enqueue_input_event(Web::KeyEvent event)
{
    ViewImplementation::enqueue_input_event(move(event));
}

void WebViewBridge::enqueue_input_event(Web::PinchEvent event)
{
    ViewImplementation::enqueue_input_event(move(event));
}

Optional<WebViewBridge::Paintable> WebViewBridge::paintable()
{
    auto frame = backing_stores().displayed_frame();
    if (!frame.has_value() || !frame->shared_image_buffer)
        return {};
    return Paintable { frame->shared_image_buffer, frame->size };
}

void WebViewBridge::update_zoom()
{
    WebView::ViewImplementation::update_zoom();

    if (on_zoom_level_changed)
        on_zoom_level_changed();
}

Web::DevicePixelSize WebViewBridge::viewport_size() const
{
    return m_viewport_size.to_type<Web::DevicePixels>();
}

Gfx::IntPoint WebViewBridge::to_content_position(Gfx::IntPoint widget_position) const
{
    return scale_for_device(widget_position, device_pixel_ratio());
}

Gfx::IntPoint WebViewBridge::to_widget_position(Gfx::IntPoint content_position) const
{
    return scale_for_device(content_position, inverse_device_pixel_ratio());
}

void WebViewBridge::did_change_state()
{
    if (on_state_change)
        on_state_change();
}

void WebViewBridge::did_request_context_menu(WebView::ContextMenuRequest request)
{
    if (on_request_context_menu)
        on_request_context_menu(move(request));
}

}
