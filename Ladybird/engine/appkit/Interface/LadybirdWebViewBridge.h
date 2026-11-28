/*
 * Copyright (c) 2023-2026, Tim Flynn <trflynn89@ladybird.org>
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#pragma once

#include <AK/Optional.h>
#include <AK/Vector.h>
#include <AK/kmalloc.h>
#include <LibGfx/Point.h>
#include <LibGfx/Rect.h>
#include <LibGfx/Size.h>
#include <LibWebCommon/Page/InputEvent.h>
#include <LibWebView/BrowsingSession.h>
#include <LibWebView/ViewImplementation.h>

namespace Ladybird {

// A tab's view in OpenArc's process, which plays the part of Ladybird's Hub: it holds the tab's pages, as the Hub's View
// does, and shows their frames itself rather than through a UI process.
class WebViewBridge final : public WebView::ViewImplementation {
public:
    AK_ALLOC_WITH_KMALLOC;

    struct InitialState {
        WebView::IsPrivate is_private { WebView::IsPrivate::No };
        double device_pixel_ratio { 1.0 };
        double maximum_frames_per_second { 60.0 };
        Optional<u64> display_id;
        Optional<ScreenRects> screen_rects;
    };

    static NonnullOwnPtr<WebViewBridge> create(InitialState);
    virtual ~WebViewBridge() override;

    // Starts the tab, or for a page's window.open, takes the browsing context the page made.
    void initialize(Optional<WebView::CanonicalTraversable&> = {});
    InitialState initial_state_for_related_view() const;

    void set_device_pixel_ratio(double device_pixel_ratio);
    double inverse_device_pixel_ratio() const { return 1.0 / device_pixel_ratio(); }

    void set_viewport_rect(Gfx::IntRect);
    void set_screen_rects(ScreenRects);

    void update_palette();

    void enqueue_input_event(Web::MouseEvent);
    void enqueue_input_event(Web::DragEvent);
    void enqueue_input_event(Web::KeyEvent);
    void enqueue_input_event(Web::PinchEvent);

    struct Paintable {
        Gfx::SharedImageBuffer const* shared_image_buffer { nullptr };
        Gfx::IntSize bitmap_size;
    };
    Optional<Paintable> paintable();

    Function<void()> on_zoom_level_changed;
    Function<void(WebView::ContextMenuRequest)> on_request_context_menu;
    // Something the view reports about itself changed, such as whether it can go back.
    Function<void()> on_state_change;

private:
    explicit WebViewBridge(InitialState);

    virtual void update_zoom() override;
    virtual Core::AnonymousBuffer system_theme() override { return m_system_theme; }
    virtual Optional<ScreenRects> screen_rects() const override { return m_screen_rects; }
    virtual Web::DevicePixelSize viewport_size() const override;
    virtual Gfx::IntPoint to_content_position(Gfx::IntPoint widget_position) const override;
    virtual Gfx::IntPoint to_widget_position(Gfx::IntPoint content_position) const override;
    virtual void did_request_context_menu(WebView::ContextMenuRequest) override;
    virtual void did_change_state() override;

    Core::AnonymousBuffer m_system_theme;
    Optional<ScreenRects> m_screen_rects;
    Gfx::IntSize m_viewport_size;
};

}
