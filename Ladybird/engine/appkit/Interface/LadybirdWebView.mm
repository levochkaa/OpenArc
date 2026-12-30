/*
 * Copyright (c) 2023-2026, Tim Flynn <trflynn89@ladybird.org>
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#include <AK/Function.h>
#include <AK/NonnullRefPtr.h>
#include <AK/Optional.h>
#include <AK/RefCounted.h>
#include <Interface/LadybirdWebViewBridge.h>
#include <LibURL/URL.h>
#include <LibWakeLock/DisplaySleepInhibitor.h>
#include <LibWebCommon/HTML/SelectedFile.h>
#include <LibWebView/Application.h>
#include <LibWebView/CrashReportStore.h>
#include <LibWebView/URL.h>
#include <LibWebView/Utilities.h>

#import <Interface/Event.h>
#import <Interface/LadybirdWebView.h>
#import <Interface/SelectDropdown.h>
#import <IOSurface/IOSurface.h>
#import <Metal/Metal.h>
#import <QuartzCore/CAMetalLayer.h>
#import <UniformTypeIdentifiers/UniformTypeIdentifiers.h>
#import <Utilities/Conversions.h>
#import <Utilities/DictionaryLookup.h>

#if !__has_feature(objc_arc)
#    error "This project requires ARC"
#endif

// Calls to [NSCursor hide] and [NSCursor unhide] must be balanced. We use this struct to ensure
// we only call [NSCursor hide] once and to ensure that we do call [NSCursor unhide].
// https://developer.apple.com/documentation/appkit/nscursor#1651301
struct HideCursor {
    HideCursor()
    {
        [NSCursor hide];
    }

    ~HideCursor()
    {
        [NSCursor unhide];
    }
};

class ExternalURLConfirmation final : public RefCounted<ExternalURLConfirmation> {
public:
    explicit ExternalURLConfirmation(Function<void(bool)> on_complete)
        : m_on_complete(move(on_complete))
    {
    }

    void complete(bool accepted)
    {
        if (!m_on_complete)
            return;
        auto on_complete = move(m_on_complete);
        on_complete(accepted);
    }

private:
    Function<void(bool)> m_on_complete;
};

static Optional<u64> display_id_for_screen(NSScreen* screen)
{
    if (screen == nil)
        return {};

    NSNumber* screen_number = [[screen deviceDescription] objectForKey:@"NSScreenNumber"];
    if (screen_number == nil)
        return {};

    return static_cast<u64>([screen_number unsignedLongLongValue]);
}

// The screens in device pixels, top-left first as the web has them; the first is the main screen, which holds the menu bar.
static Optional<WebView::ViewImplementation::ScreenRects> current_screen_rects()
{
    auto* screens = [NSScreen screens];
    if ([screens count] == 0)
        return {};

    auto main_screen_height = [screens[0] frame].size.height;
    WebView::ViewImplementation::ScreenRects result;
    for (NSScreen* screen in screens) {
        auto device_pixel_ratio = [screen backingScaleFactor];
        auto to_device_pixels = [&](NSRect rect) {
            auto top = main_screen_height - NSMaxY(rect);
            return Web::DevicePixelRect(rect.origin.x * device_pixel_ratio, top * device_pixel_ratio, rect.size.width * device_pixel_ratio, rect.size.height * device_pixel_ratio);
        };
        result.rects.append(to_device_pixels([screen frame]));
        result.available_rects.append(to_device_pixels([screen visibleFrame]));
    }
    return result;
}

static bool is_browser_reserved_key_equivalent(NSEvent* event)
{
    auto modifiers = event.modifierFlags & (NSEventModifierFlagCommand | NSEventModifierFlagControl | NSEventModifierFlagOption | NSEventModifierFlagShift);
    auto* characters = [[event charactersIgnoringModifiers] lowercaseString];
    if ([characters length] != 1)
        return false;

    unichar character = [characters characterAtIndex:0];
    if (modifiers == (NSEventModifierFlagCommand | NSEventModifierFlagShift))
        return character == 'n';
    if (modifiers != NSEventModifierFlagCommand)
        return false;

    return character == 'l'
        || character == 'n'
        || character == 'q'
        || character == 'r'
        || character == 't'
        || character == 'w';
}

static Web::DevicePixelPoint node_picker_position_for(Ladybird::WebViewBridge const& web_view_bridge, Web::DevicePixelPoint widget_position)
{
    return {
        widget_position.x().value() * web_view_bridge.device_pixel_ratio(),
        widget_position.y().value() * web_view_bridge.device_pixel_ratio(),
    };
}

// A context menu item's action, as a block.
@interface LadybirdMenuAction : NSObject
@property (nonatomic, copy) void (^handler)(void);
- (void)perform:(id)sender;
@end

@implementation LadybirdMenuAction
- (void)perform:(id)sender
{
    if (self.handler)
        self.handler();
}
@end

// The answer to a passkey question, shared by the block that waits for the user.
struct LadybirdPasskeyChoice final : public RefCounted<LadybirdPasskeyChoice> {
    explicit LadybirdPasskeyChoice(WebView::PasskeyChoiceCallback function)
        : function(move(function))
    {
    }

    WebView::PasskeyChoiceCallback function;
};

@interface LadybirdWebViewContentLayer : CALayer
@end

@implementation LadybirdWebViewContentLayer
- (void)display
{
    [self.delegate displayLayer:self];
}
@end

@interface LadybirdWebView () <NSDraggingDestination>
{
    OwnPtr<Ladybird::WebViewBridge> m_web_view_bridge;
    u64 m_color_picker_id;
    Optional<WakeLock::DisplaySleepInhibitor> m_screen_display_sleep_inhibitor;

    Optional<HideCursor> m_hidden_cursor;

    // While a page has the pointer locked, the cursor stays hidden where it was locked, detached from the mouse, and
    // the page hears how far the mouse moves.
    Optional<HideCursor> m_pointer_lock_hidden_cursor;
    bool m_pointer_is_locked;
    NSPoint m_pointer_lock_position;

    id<MTLDevice> m_metal_device;
    id<MTLCommandQueue> m_metal_queue;

    // We have to send key events for modifer keys, but AppKit does not generate key down/up events when only a modifier
    // key is pressed. Instead, we only receive an event that the modifier flags have changed, and we must determine for
    // ourselves whether the modifier key was pressed or released.
    NSEventModifierFlags m_modifier_flags;

    NSInteger m_last_pressure_stage;
}

@property (nonatomic, weak) id<LadybirdWebViewObserver> observer;
@property (nonatomic, strong) SelectDropdown* select_dropdown;
@property (nonatomic, strong) NSTextField* status_label;
@property (nonatomic, strong) NSBox* crash_overlay;
@property (nonatomic, strong) NSTextField* crash_overlay_url;
@property (nonatomic, strong) NSAlert* dialog;
@property (nonatomic, strong) NSAlert* external_url_confirmation_dialog;
@property (nonatomic, strong) NSOpenPanel* file_picker;
@property (nonatomic, strong) NSPopover* validation_message;
@property (nonatomic, strong) NSAlert* passkey_prompt;
@property (nonatomic, strong) NSMagnificationGestureRecognizer* pinch_recognizer;

// NSEvent does not provide a way to mark whether it has been handled, nor can we attach user data to the event. So
// when we dispatch the event for a second time after WebContent has had a chance to handle it, we must track that
// event ourselves to prevent indefinitely repeating the event.
@property (nonatomic, strong) NSEvent* event_being_redispatched;

// To handle key events after dead key processing, we need to hold onto the originating key-down event.
@property (nonatomic, strong) NSEvent* current_key_down_event;

// Length of the marked text (input-method preedit) currently shown in the focused editable. LibWeb owns the marked-text
// range and replaces the preedit itself. The UI keeps this length only to answer the NSTextInputClient range queries.
@property (nonatomic, assign) NSUInteger marked_text_length;

@end

// NSColorPanel only exposes a target setter, so track the owner of its shared instance ourselves.
static __weak LadybirdWebView* s_color_panel_owner;

@implementation LadybirdWebView

@synthesize status_label = _status_label;
@synthesize crash_overlay = _crash_overlay;

- (instancetype)init:(id<LadybirdWebViewObserver>)observer
           isPrivate:(WebView::IsPrivate)is_private
{
    if (self = [self initWebView:observer isPrivate:is_private parent:nil]) {
        m_web_view_bridge->initialize();
    }

    return self;
}

- (void)dealloc
{
    [[NSNotificationCenter defaultCenter] removeObserver:self];
    [self releasePointerFromLock];
}

- (instancetype)initAsChild:(id<LadybirdWebViewObserver>)observer
                     parent:(LadybirdWebView*)parent
                traversable:(WebView::CanonicalTraversable&)traversable
{
    if (self = [self initWebView:observer isPrivate:[parent view].is_private() parent:parent]) {
        m_web_view_bridge->initialize(traversable);
    }

    return self;
}

- (instancetype)initWebView:(id<LadybirdWebViewObserver>)observer
                  isPrivate:(WebView::IsPrivate)is_private
                     parent:(LadybirdWebView*)parent
{
    if (self = [super init]) {
        self.observer = observer;

        if (WebView::Application::web_content_options().force_cpu_painting != WebView::ForceCPUPainting::Yes) {
            m_metal_device = MTLCreateSystemDefaultDevice();
            m_metal_queue = [m_metal_device newCommandQueue];
        }

        Ladybird::WebViewBridge::InitialState initial_state;
        if (parent) {
            initial_state = parent->m_web_view_bridge->initial_state_for_related_view();
        } else {
            // The screen the window opens on.
            initial_state.is_private = is_private;
            initial_state.device_pixel_ratio = [[NSScreen mainScreen] backingScaleFactor];
            initial_state.maximum_frames_per_second = [[NSScreen mainScreen] maximumFramesPerSecond];
            initial_state.display_id = display_id_for_screen([NSScreen mainScreen]);
            initial_state.screen_rects = current_screen_rects();
        }

        m_web_view_bridge = Ladybird::WebViewBridge::create(move(initial_state));
        [self setWebViewCallbacks];

        [[NSNotificationCenter defaultCenter] addObserver:self
                                                 selector:@selector(inputSourceDidChange:)
                                                     name:NSTextInputContextKeyboardSelectionDidChangeNotification
                                                   object:nil];

        auto* area = [[NSTrackingArea alloc] initWithRect:[self bounds]
                                                  options:NSTrackingActiveInKeyWindow | NSTrackingInVisibleRect | NSTrackingMouseEnteredAndExited | NSTrackingMouseMoved
                                                    owner:self
                                                 userInfo:nil];
        [self addTrackingArea:area];

        [self registerForDraggedTypes:[NSArray arrayWithObjects:NSPasteboardTypeFileURL, nil]];

        // A locked pointer goes back to the user when the window or the app stops taking input.
        [[NSNotificationCenter defaultCenter] addObserver:self
                                                 selector:@selector(giveUpPointerLock:)
                                                     name:NSWindowDidResignKeyNotification
                                                   object:nil];
        [[NSNotificationCenter defaultCenter] addObserver:self
                                                 selector:@selector(giveUpPointerLock:)
                                                     name:NSApplicationDidResignActiveNotification
                                                   object:nil];

        self.pinch_recognizer = [[NSMagnificationGestureRecognizer alloc] initWithTarget:self
                                                                                  action:@selector(onPinch:)];
        [self addGestureRecognizer:self.pinch_recognizer];

        m_modifier_flags = 0;
        m_last_pressure_stage = 0;
        m_pointer_is_locked = false;
    }

    return self;
}

#pragma mark - Public methods

- (void)loadURL:(URL::URL const&)url
{
    m_web_view_bridge->load_from_browser_ui(url);
}

- (WebView::ViewImplementation&)view
{
    return *m_web_view_bridge;
}

- (String const&)handle
{
    return m_web_view_bridge->handle();
}

- (void)setWindowPosition:(Gfx::IntPoint)position
{
    m_web_view_bridge->set_window_position(Ladybird::compute_origin_relative_to_window([self window], position));
}

- (void)setWindowSize:(Gfx::IntSize)size
{
    m_web_view_bridge->set_window_size(size);
}

- (void)handleResize
{
    auto size = Ladybird::ns_size_to_gfx_size([[self window] frame].size);
    [self setWindowSize:size];

    [self updateViewportRect];
    [self updateStatusLabelPosition];
}

- (void)handleDevicePixelRatioChange
{
    m_web_view_bridge->set_device_pixel_ratio([[self window] backingScaleFactor]);
    [self updateViewportRect];
    [self updateStatusLabelPosition];
}

- (void)handleDisplayRefreshRateChange
{
    auto* screen = [[self window] screen];
    // The headroom the screen gives above SDR white now, while it can show HDR at all.
    Optional<float> high_dynamic_range_headroom;
    if (screen != nil && [screen maximumPotentialExtendedDynamicRangeColorComponentValue] > 1.0)
        high_dynamic_range_headroom = max(1.f, static_cast<float>([screen maximumExtendedDynamicRangeColorComponentValue]));
    m_web_view_bridge->set_display_metadata(display_id_for_screen(screen), [screen maximumFramesPerSecond], high_dynamic_range_headroom);
    if (auto screen_rects = current_screen_rects(); screen_rects.has_value())
        m_web_view_bridge->set_screen_rects(screen_rects.release_value());
}

- (void)handleEnteredFullScreen
{
    m_web_view_bridge->set_is_fullscreen(Web::ViewportIsFullscreen::Yes);
}

- (void)handleExitedFullScreen
{
    m_web_view_bridge->set_is_fullscreen(Web::ViewportIsFullscreen::No);
}

- (void)handleExitFullScreen
{
    m_web_view_bridge->exit_fullscreen();
}

- (void)handleVisibility:(BOOL)is_visible
{
    m_web_view_bridge->set_system_visibility_state(is_visible
            ? Web::HTML::VisibilityState::Visible
            : Web::HTML::VisibilityState::Hidden);
}

- (void)showValidationMessage:(NSString*)message at:(NSPoint)point
{
    [self.validation_message close];

    auto* label = [NSTextField wrappingLabelWithString:message];
    label.preferredMaxLayoutWidth = 320;
    label.translatesAutoresizingMaskIntoConstraints = NO;

    auto* content = [[NSView alloc] init];
    [content addSubview:label];
    [NSLayoutConstraint activateConstraints:@[
        [label.leadingAnchor constraintEqualToAnchor:content.leadingAnchor constant:12],
        [label.trailingAnchor constraintEqualToAnchor:content.trailingAnchor constant:-12],
        [label.topAnchor constraintEqualToAnchor:content.topAnchor constant:8],
        [label.bottomAnchor constraintEqualToAnchor:content.bottomAnchor constant:-8],
    ]];

    auto* controller = [[NSViewController alloc] init];
    controller.view = content;
    content.frame = NSMakeRect(0, 0, MIN(label.intrinsicContentSize.width, 320) + 24, label.fittingSize.height + 16);

    auto* popover = [[NSPopover alloc] init];
    popover.contentViewController = controller;
    popover.behavior = NSPopoverBehaviorTransient;
    popover.animates = NO;
    self.validation_message = popover;
    // The position Ladybird sends is just below the field, so the popover points up at it.
    [popover showRelativeToRect:NSMakeRect(point.x, point.y - 1, 1, 1) ofView:self preferredEdge:NSRectEdgeMaxY];

    __weak NSPopover* weak_popover = popover;
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 5 * NSEC_PER_SEC), dispatch_get_main_queue(), ^{
        [weak_popover close];
    });
}

// Asks which passkey to sign in with, or where to keep a new one, in a sheet on the page's window. Ladybird keeps the
// passkeys in the keychain and verifies the user with macOS's own prompt after the choice.
- (void)askForPasskeyChoice:(WebView::PasskeyChoiceKind)kind
                       site:(NSString*)site
                    options:(Vector<Utf16String> const&)options
                   onChoice:(WebView::PasskeyChoiceCallback)on_choice
{
    [self dismissPasskeyPrompt];
    auto choice = make_ref_counted<LadybirdPasskeyChoice>(move(on_choice));
    auto answer = [choice](Optional<u32> index) {
        auto function = move(choice->function);
        choice->function = nullptr;
        if (function)
            function(index);
    };

    // A passkey offered beside a form field the user is typing in would take the keyboard from the field; the user
    // signs in with a passkey through the site's own button instead.
    if (kind == WebView::PasskeyChoiceKind::AccountForFormControl || [self window] == nil) {
        answer({});
        return;
    }

    bool is_for_new_passkey = kind == WebView::PasskeyChoiceKind::Authenticator || kind == WebView::PasskeyChoiceKind::OtherWaysToCreate;
    bool is_other_ways = kind == WebView::PasskeyChoiceKind::OtherWaysToSignIn || kind == WebView::PasskeyChoiceKind::OtherWaysToCreate || kind == WebView::PasskeyChoiceKind::PasskeysNotRead;

    auto* alert = [[NSAlert alloc] init];
    NSPopUpButton* popup = nil;
    if (options.is_empty()) {
        alert.messageText = [NSString stringWithFormat:@"No passkey for %@", site];
        alert.informativeText = @"Passkeys from other browsers and from iCloud Keychain are not available on this engine. Sign in another way, then create a passkey here.";
        [alert addButtonWithTitle:@"OK"];
    } else {
        alert.messageText = is_for_new_passkey ? [NSString stringWithFormat:@"Create a passkey for %@", site] : [NSString stringWithFormat:@"Sign in to %@", site];
        if (kind == WebView::PasskeyChoiceKind::PasskeysNotRead)
            alert.informativeText = @"Your passkeys could not be read from the keychain.";
        else if (is_other_ways)
            alert.informativeText = @"macOS could not confirm that it is you.";
        else
            alert.informativeText = is_for_new_passkey ? @"Choose where to keep the passkey." : @"Choose a passkey to sign in with.";

        popup = [[NSPopUpButton alloc] initWithFrame:NSMakeRect(0, 0, 280, 26) pullsDown:NO];
        for (auto const& option : options)
            [popup addItemWithTitle:Ladybird::utf16_string_to_ns_string(option)];
        if (options.size() > 1)
            alert.accessoryView = popup;
        [alert addButtonWithTitle:options.size() > 1 ? @"Continue" : [popup itemTitleAtIndex:0]];
        [alert addButtonWithTitle:@"Cancel"];
    }

    self.passkey_prompt = alert;
    __weak LadybirdWebView* weak_self = self;
    [alert beginSheetModalForWindow:[self window]
                  completionHandler:^(NSModalResponse response) {
                      LadybirdWebView* strong_self = weak_self;
                      // A prompt Ladybird took away has no answer.
                      if (strong_self == nil || strong_self.passkey_prompt != alert)
                          return;
                      strong_self.passkey_prompt = nil;
                      if (popup != nil && response == NSAlertFirstButtonReturn)
                          answer(static_cast<u32>(popup.indexOfSelectedItem));
                      else
                          answer({});
                  }];
}

- (void)dismissPasskeyPrompt
{
    auto* alert = self.passkey_prompt;
    if (alert == nil)
        return;
    self.passkey_prompt = nil;
    [[self window] endSheet:alert.window returnCode:NSModalResponseCancel];
}

- (void)findInPage:(NSString*)query
    caseSensitivity:(CaseSensitivity)case_sensitivity
{
    m_web_view_bridge->find_in_page(Ladybird::ns_string_to_utf16_string(query), case_sensitivity);
}

- (void)findInPageNextMatch
{
    m_web_view_bridge->find_in_page_next_match();
}

- (void)findInPagePreviousMatch
{
    m_web_view_bridge->find_in_page_previous_match();
}

- (CGImageRef)copyCurrentFrame
{
    auto paintable = m_web_view_bridge->paintable();
    if (!paintable.has_value() || !paintable->shared_image_buffer)
        return nullptr;
    auto [shared_image_buffer, bitmap_size] = *paintable;
    if (bitmap_size.is_empty())
        return nullptr;

    // The backing store is reused for later frames, so the picture keeps a copy of its pixels: from the CPU bitmap,
    // or from the IOSurface WebContent painted on the GPU.
    CFDataRef data = nullptr;
    size_t pitch = 0;
    auto width = static_cast<size_t>(bitmap_size.width());
    auto height = static_cast<size_t>(bitmap_size.height());
    if (auto bitmap = shared_image_buffer->bitmap_if_present(); bitmap && bitmap->format() == Gfx::BitmapFormat::BGRA8888) {
        width = min(width, static_cast<size_t>(bitmap->width()));
        height = min(height, static_cast<size_t>(bitmap->height()));
        pitch = bitmap->pitch();
        data = CFDataCreate(nullptr, bitmap->scanline_u8(0), pitch * height);
    } else if (auto* surface = (IOSurfaceRef)shared_image_buffer->iosurface_handle().core_foundation_pointer()) {
        IOSurfaceLock(surface, kIOSurfaceLockReadOnly, nullptr);
        width = min(width, IOSurfaceGetWidth(surface));
        height = min(height, IOSurfaceGetHeight(surface));
        pitch = IOSurfaceGetBytesPerRow(surface);
        data = CFDataCreate(nullptr, static_cast<UInt8 const*>(IOSurfaceGetBaseAddress(surface)), pitch * height);
        IOSurfaceUnlock(surface, kIOSurfaceLockReadOnly, nullptr);
    }
    if (!data)
        return nullptr;
    auto* provider = CGDataProviderCreateWithCFData(data);
    static auto* color_space = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
    auto* image = CGImageCreate(width, height, 8, 32, pitch, color_space,
        kCGBitmapByteOrder32Little | kCGImageAlphaFirst, provider, nullptr, NO, kCGRenderingIntentDefault);
    CGDataProviderRelease(provider);
    CFRelease(data);
    return image;
}

- (void)requestClose
{
    m_web_view_bridge->request_close();
}

- (Function<void()>)prepareForImmediateClose
{
    return m_web_view_bridge->prepare_for_close_without_prompting();
}

- (BOOL)needsBeforeUnloadCheck
{
    return m_web_view_bridge->needs_beforeunload_check();
}

#pragma mark - Private methods

- (void)updateViewportRect
{
    auto viewport_rect = Ladybird::ns_rect_to_gfx_rect([self frame]);
    m_web_view_bridge->set_viewport_rect(viewport_rect);
}

- (void)updateStatusLabelPosition
{
    static constexpr CGFloat LABEL_INSET = 10;

    if (_status_label == nil || [[self status_label] isHidden]) {
        return;
    }

    auto visible_rect = [self visibleRect];
    auto status_label_rect = [self.status_label frame];

    auto position = NSMakePoint(LABEL_INSET, visible_rect.origin.y + visible_rect.size.height - status_label_rect.size.height - LABEL_INSET);
    [self.status_label setFrameOrigin:position];
}

- (void)setWebViewCallbacks
{
    // We need to make sure that these callbacks don't cause reference cycles.
    // By default, capturing self will copy a strong reference to self in ARC.
    __weak LadybirdWebView* weak_self = self;

    m_web_view_bridge->on_ready_to_paint = [weak_self]() {
        LadybirdWebView* self = weak_self;
        if (self == nil)
            return;
        if (m_metal_device)
            [self presentMetalFrame];
        else
            [self.layer setNeedsDisplay];
    };

    m_web_view_bridge->on_new_web_view = [weak_self](auto activate_tab, auto, WebView::CanonicalTraversable& traversable) {
        LadybirdWebView* self = weak_self;
        if (self == nil) {
            return String {};
        }

        return [self.observer onCreateChildTab:{}
                                   activateTab:activate_tab
                                   traversable:traversable];
    };

    m_web_view_bridge->on_activate_tab = [weak_self]() {
        LadybirdWebView* self = weak_self;
        if (self == nil) {
            return;
        }
        [[self window] orderFront:nil];
    };

    m_web_view_bridge->on_close = [weak_self]() {
        LadybirdWebView* self = weak_self;
        if (self == nil) {
            return;
        }
        [[self window] close];
    };

    m_web_view_bridge->on_load_start = [weak_self]() {
        LadybirdWebView* self = weak_self;
        if (self == nil) {
            return;
        }
        if (_status_label != nil) {
            [self.status_label setHidden:YES];
        }
    };

    m_web_view_bridge->on_crash_overlay_state_change = [weak_self](bool active) {
        LadybirdWebView* self = weak_self;
        if (self == nil) {
            return;
        }
        if (active) {
            auto* overlay = self.crash_overlay;
            [self.crash_overlay_url setStringValue:Ladybird::string_to_ns_string(self->m_web_view_bridge->crash_overlay_failed_url())];
            [overlay setHidden:NO];
            [self addSubview:overlay positioned:NSWindowAbove relativeTo:nil];
        } else if (self->_crash_overlay != nil) {
            [self.crash_overlay setHidden:YES];
        }
    };

    m_web_view_bridge->on_web_content_crashed = [weak_self](auto) {
        LadybirdWebView* self = weak_self;
        if (self == nil)
            return;

        [self withdrawDialog];
        [self withdrawFilePicker];
        if (self.external_url_confirmation_dialog != nil) {
            // NB: Not cleared first; its completion handler stays in the UI process and must still run to
            //     complete the pending external URL request.
            [[self window] endSheet:[self.external_url_confirmation_dialog window] returnCode:NSModalResponseCancel];
        }
        [self.select_dropdown closeWithoutReporting];
        [self withdrawColorPicker];
    };

    m_web_view_bridge->on_loading_state_change = [weak_self](bool is_loading) {
        LadybirdWebView* self = weak_self;
        if (self == nil) {
            return;
        }
        if (is_loading)
            [self.observer onLoadStart];
        else
            [self.observer onLoadFinish];
    };
    if (m_web_view_bridge->is_loading())
        m_web_view_bridge->on_loading_state_change(true);

    m_web_view_bridge->on_url_change = [weak_self](auto const& url) {
        LadybirdWebView* self = weak_self;
        if (self == nil) {
            return;
        }
        [self.observer onURLChange:url];
    };

    m_web_view_bridge->on_title_change = [weak_self](auto const& title) {
        LadybirdWebView* self = weak_self;
        if (self == nil) {
            return;
        }
        [self.observer onTitleChange:title];
    };

    m_web_view_bridge->on_pointer_lock_change = [weak_self](bool locked, String const&) {
        LadybirdWebView* self = weak_self;
        if (self == nil) {
            return;
        }
        if (locked)
            [self lockPointer];
        else
            [self releasePointerFromLock];
    };

    m_web_view_bridge->on_favicon_change = [weak_self](auto const& bitmap, auto const&) {
        LadybirdWebView* self = weak_self;
        if (self == nil) {
            return;
        }
        [self.observer onFaviconChange:bitmap];
    };

    m_web_view_bridge->on_finish_handling_key_event = [weak_self](auto const& key_event) {
        LadybirdWebView* self = weak_self;
        if (self == nil) {
            return;
        }
        auto* event = Ladybird::key_event_to_ns_event(key_event);

        self.event_being_redispatched = event;
        [NSApp sendEvent:event];
        self.event_being_redispatched = nil;
    };

    m_web_view_bridge->on_finish_handling_drag_event = [weak_self](auto const& event) {
        LadybirdWebView* self = weak_self;
        if (self == nil) {
            return;
        }

        if (event.type != Web::DragEvent::Type::Drop) {
            return;
        }

        if (auto urls = Ladybird::drag_event_url_list(event); !urls.is_empty()) {
            self->m_web_view_bridge->load_from_browser_ui(urls[0]);

            for (size_t i = 1; i < urls.size(); ++i) {
                if (WebView::is_url_handled_internally(urls[i]))
                    [self.observer onCreateNewTab:urls[i] activateTab:Web::HTML::ActivateTab::No];
                else
                    self->m_web_view_bridge->open_url_in_new_tab(urls[i], Web::HTML::ActivateTab::No);
            }
        }
    };

    m_web_view_bridge->on_request_dictionary_lookup = [weak_self](auto const& lookup, auto position) {
        LadybirdWebView* self = weak_self;
        if (self == nil) {
            return;
        }

        Ladybird::show_dictionary_lookup(self, lookup, Ladybird::gfx_point_to_ns_point(position));
    };

    m_web_view_bridge->on_cursor_change = [weak_self](auto cursor) {
        LadybirdWebView* self = weak_self;
        if (self == nil) {
            return;
        }
        cursor.visit(
            [](Gfx::ImageCursor const& image_cursor) {
                auto* cursor_image = Ladybird::gfx_bitmap_to_ns_image(*image_cursor.bitmap.bitmap());
                auto hotspot = Ladybird::gfx_point_to_ns_point(image_cursor.hotspot);

                [[[NSCursor alloc] initWithImage:cursor_image hotSpot:hotspot] set];
            },
            [&self](Gfx::StandardCursor standard_cursor) {
                if (standard_cursor == Gfx::StandardCursor::Hidden) {
                    if (!m_hidden_cursor.has_value()) {
                        m_hidden_cursor.emplace();
                    }

                    return;
                }

                m_hidden_cursor.clear();

                switch (standard_cursor) {
                case Gfx::StandardCursor::Arrow:
                    [[NSCursor arrowCursor] set];
                    break;
                case Gfx::StandardCursor::Crosshair:
                    [[NSCursor crosshairCursor] set];
                    break;
                case Gfx::StandardCursor::IBeam:
                    [[NSCursor IBeamCursor] set];
                    break;
                case Gfx::StandardCursor::ResizeHorizontal:
                    [[NSCursor resizeLeftRightCursor] set];
                    break;
                case Gfx::StandardCursor::ResizeVertical:
                    [[NSCursor resizeUpDownCursor] set];
                    break;
                case Gfx::StandardCursor::ResizeDiagonalTLBR:
                    if (@available(macOS 15.0, *))
                        [[NSCursor frameResizeCursorFromPosition:NSCursorFrameResizePositionBottomRight
                                                    inDirections:NSCursorFrameResizeDirectionsAll] set];
                    else
                        // FIXME: AppKit does not have a corresponding cursor, so we should make one.
                        [[NSCursor arrowCursor] set];
                    break;
                case Gfx::StandardCursor::ResizeDiagonalBLTR:
                    if (@available(macOS 15.0, *))
                        [[NSCursor frameResizeCursorFromPosition:NSCursorFrameResizePositionBottomLeft
                                                    inDirections:NSCursorFrameResizeDirectionsAll] set];
                    else
                        // FIXME: AppKit does not have a corresponding cursor, so we should make one.
                        [[NSCursor arrowCursor] set];
                    break;
                case Gfx::StandardCursor::ResizeColumn:
                    [[NSCursor resizeLeftRightCursor] set];
                    break;
                case Gfx::StandardCursor::ResizeRow:
                    [[NSCursor resizeUpDownCursor] set];
                    break;
                case Gfx::StandardCursor::Hand:
                    [[NSCursor pointingHandCursor] set];
                    break;
                case Gfx::StandardCursor::Help:
                    // FIXME: AppKit does not have a corresponding cursor, so we should make one.
                    [[NSCursor arrowCursor] set];
                    break;
                case Gfx::StandardCursor::OpenHand:
                    [[NSCursor openHandCursor] set];
                    break;
                case Gfx::StandardCursor::Drag:
                    [[NSCursor closedHandCursor] set];
                    break;
                case Gfx::StandardCursor::DragCopy:
                    [[NSCursor dragCopyCursor] set];
                    break;
                case Gfx::StandardCursor::DragLink:
                    [[NSCursor dragLinkCursor] set];
                    break;
                case Gfx::StandardCursor::Move:
                    // FIXME: AppKit does not have a corresponding cursor, so we should make one.
                    [[NSCursor dragCopyCursor] set];
                    break;
                case Gfx::StandardCursor::Wait:
                    // FIXME: AppKit does not have a corresponding cursor, so we should make one.
                    [[NSCursor arrowCursor] set];
                    break;
                case Gfx::StandardCursor::Progress:
                    // FIXME: AppKit does not have a corresponding cursor, so we should make one.
                    [[NSCursor arrowCursor] set];
                    break;
                case Gfx::StandardCursor::Disallowed:
                    [[NSCursor operationNotAllowedCursor] set];
                    break;
                case Gfx::StandardCursor::Eyedropper:
                    // FIXME: AppKit does not have a corresponding cursor, so we should make one.
                    [[NSCursor arrowCursor] set];
                    break;
                case Gfx::StandardCursor::ZoomIn:
                    if (@available(macOS 15.0, *))
                        [[NSCursor zoomInCursor] set];
                    else
                        [[NSCursor arrowCursor] set];
                    break;
                case Gfx::StandardCursor::ZoomOut:
                    if (@available(macOS 15.0, *))
                        [[NSCursor zoomOutCursor] set];
                    else
                        [[NSCursor arrowCursor] set];
                    break;
                default:
                    break;
                }
            });
    };

    m_web_view_bridge->on_zoom_level_changed = [weak_self]() {
        LadybirdWebView* self = weak_self;
        if (self == nil) {
            return;
        }
        [self updateViewportRect];
    };

    m_web_view_bridge->on_enter_tooltip_area = [weak_self](auto const& tooltip) {
        LadybirdWebView* self = weak_self;
        if (self == nil) {
            return;
        }
        self.toolTip = Ladybird::string_to_ns_string(tooltip);
    };

    m_web_view_bridge->on_leave_tooltip_area = [weak_self]() {
        LadybirdWebView* self = weak_self;
        if (self == nil) {
            return;
        }
        self.toolTip = nil;
    };

    m_web_view_bridge->on_link_hover = [weak_self](auto const& url) {
        LadybirdWebView* self = weak_self;
        if (self == nil) {
            return;
        }
        auto* url_string = Ladybird::string_to_ns_string(url.serialize());
        [self.status_label setStringValue:url_string];
        [self.status_label sizeToFit];
        [self.status_label setHidden:NO];

        [self updateStatusLabelPosition];
    };

    m_web_view_bridge->on_link_unhover = [weak_self]() {
        LadybirdWebView* self = weak_self;
        if (self == nil) {
            return;
        }
        [self.status_label setHidden:YES];
    };

    m_web_view_bridge->on_request_alert = [weak_self](URL::Origin const&, auto const& message) {
        LadybirdWebView* self = weak_self;
        if (self == nil) {
            return;
        }
        [self leaveFullscreenToAsk];
        auto* ns_message = Ladybird::utf16_string_to_ns_string(message);

        auto* dialog = [[NSAlert alloc] init];
        self.dialog = dialog;
        [dialog setMessageText:ns_message];

        [dialog beginSheetModalForWindow:[self window]
                       completionHandler:^(NSModalResponse) {
                           if (self.dialog != dialog)
                               return;
                           m_web_view_bridge->alert_closed();
                           self.dialog = nil;
                       }];
    };

    m_web_view_bridge->on_request_confirm = [weak_self](URL::Origin const&, auto const& message) {
        LadybirdWebView* self = weak_self;
        if (self == nil) {
            return;
        }
        [self leaveFullscreenToAsk];
        auto* ns_message = Ladybird::utf16_string_to_ns_string(message);

        auto* dialog = [[NSAlert alloc] init];
        self.dialog = dialog;
        [[dialog addButtonWithTitle:@"OK"] setTag:NSModalResponseOK];
        [[dialog addButtonWithTitle:@"Cancel"] setTag:NSModalResponseCancel];
        [dialog setMessageText:ns_message];

        [dialog beginSheetModalForWindow:[self window]
                       completionHandler:^(NSModalResponse response) {
                           if (self.dialog != dialog)
                               return;
                           m_web_view_bridge->confirm_closed(response == NSModalResponseOK);
                           self.dialog = nil;
                       }];
    };

    m_web_view_bridge->on_request_prompt = [weak_self](URL::Origin const&, auto const& message, auto const& default_) {
        LadybirdWebView* self = weak_self;
        if (self == nil) {
            return;
        }
        [self leaveFullscreenToAsk];
        auto* ns_message = Ladybird::utf16_string_to_ns_string(message);
        auto* ns_default = Ladybird::utf16_string_to_ns_string(default_);

        auto* input = [[NSTextField alloc] initWithFrame:NSMakeRect(0, 0, 200, 24)];
        [input setStringValue:ns_default];

        auto* dialog = [[NSAlert alloc] init];
        self.dialog = dialog;
        [[dialog addButtonWithTitle:@"OK"] setTag:NSModalResponseOK];
        [[dialog addButtonWithTitle:@"Cancel"] setTag:NSModalResponseCancel];
        [dialog setMessageText:ns_message];
        [dialog setAccessoryView:input];

        dialog.window.initialFirstResponder = input;

        [dialog beginSheetModalForWindow:[self window]
                       completionHandler:^(NSModalResponse response) {
                           if (self.dialog != dialog)
                               return;
                           Optional<Utf16String> text;

                           if (response == NSModalResponseOK) {
                               text = Ladybird::ns_string_to_utf16_string([input stringValue]);
                           }

                           m_web_view_bridge->prompt_closed(move(text));
                           self.dialog = nil;
                       }];
    };

    m_web_view_bridge->on_request_set_prompt_text = [weak_self](auto const& message) {
        LadybirdWebView* self = weak_self;
        if (self == nil) {
            return;
        }
        if (self.dialog == nil || [self.dialog accessoryView] == nil) {
            return;
        }

        auto* ns_message = Ladybird::utf16_string_to_ns_string(message);

        auto* input = (NSTextField*)[self.dialog accessoryView];
        [input setStringValue:ns_message];
    };

    m_web_view_bridge->on_request_external_url_confirmation = [weak_self](auto const& url, auto const& initiator_origin, auto const& handler, auto on_complete) {
        LadybirdWebView* self = weak_self;
        if (self == nil || self.dialog != nil || self.external_url_confirmation_dialog != nil) {
            on_complete(false);
            return;
        }

        auto initiator = initiator_origin.is_opaque() ? "This page"_string : initiator_origin.serialize();
        auto application_name = handler.application_name().is_empty() ? "another application"sv : handler.application_name().bytes_as_string_view();
        auto title = handler.application_name().is_empty() ? "Open external application?"_string : MUST(String::formatted("Open {}?", application_name));
        auto message = MUST(String::formatted("{} wants to open a {} link with {}.", initiator, url.scheme(), application_name));
        auto open_button_text = handler.application_name().is_empty() ? "Open"_string : MUST(String::formatted("Open {}", application_name));

        auto completion = adopt_ref(*new ExternalURLConfirmation(AK::move(on_complete)));

        self.external_url_confirmation_dialog = [[NSAlert alloc] init];
        [[self.external_url_confirmation_dialog addButtonWithTitle:Ladybird::string_to_ns_string(open_button_text)] setTag:NSModalResponseOK];
        [[self.external_url_confirmation_dialog addButtonWithTitle:@"Cancel"] setTag:NSModalResponseCancel];
        [self.external_url_confirmation_dialog setMessageText:Ladybird::string_to_ns_string(title)];
        [self.external_url_confirmation_dialog setInformativeText:Ladybird::string_to_ns_string(message)];

        auto* window = [self window];
        if (window == nil) {
            self.external_url_confirmation_dialog = nil;
            completion->complete(false);
            return;
        }

        [self.external_url_confirmation_dialog beginSheetModalForWindow:window
                                                      completionHandler:^(NSModalResponse response) {
                                                          self.external_url_confirmation_dialog = nil;
                                                          completion->complete(response == NSModalResponseOK);
                                                      }];
    };

    m_web_view_bridge->on_request_accept_dialog = [weak_self]() {
        LadybirdWebView* self = weak_self;
        if (self == nil || self.dialog == nil) {
            return;
        }

        [[self window] endSheet:[[self dialog] window]
                     returnCode:NSModalResponseOK];
    };

    m_web_view_bridge->on_request_dismiss_dialog = [weak_self]() {
        LadybirdWebView* self = weak_self;
        if (self == nil || self.dialog == nil) {
            return;
        }

        [[self window] endSheet:[[self dialog] window]
                     returnCode:NSModalResponseCancel];
    };

    // The frame that asked is gone: nothing waits for an answer any more.
    m_web_view_bridge->on_withdraw_dialog = [weak_self]() { [weak_self withdrawDialog]; };
    m_web_view_bridge->on_withdraw_file_picker = [weak_self]() { [weak_self withdrawFilePicker]; };
    m_web_view_bridge->on_withdraw_color_picker = [weak_self]() { [weak_self withdrawColorPicker]; };

    m_web_view_bridge->on_request_color_picker = [weak_self](u64 picker_id, Color current_color) {
        LadybirdWebView* self = weak_self;
        if (self == nil) {
            return;
        }
        auto* panel = [NSColorPanel sharedColorPanel];
        // The one panel moves on from another tab's picker, which ends with the colour it has: Ladybird gives that tab no
        // new picker while it waits for the answer.
        [s_color_panel_owner finishColorPicker];
        [panel setColor:Ladybird::gfx_color_to_ns_color(current_color)];
        [panel setShowsAlpha:NO];

        NSNotificationCenter* notification_center = [NSNotificationCenter defaultCenter];
        s_color_panel_owner = self;
        self->m_color_picker_id = picker_id;
        [panel setTarget:self];
        [panel setAction:@selector(colorPickerUpdate:)];

        [notification_center addObserver:self
                                selector:@selector(colorPickerClosed:)
                                    name:NSWindowWillCloseNotification
                                  object:panel];

        [panel makeKeyAndOrderFront:nil];
    };

    m_web_view_bridge->on_request_file_picker = [weak_self](auto const& accepted_file_types, auto allow_multiple_files) {
        LadybirdWebView* self = weak_self;
        if (self == nil) {
            return;
        }
        auto* panel = [NSOpenPanel openPanel];
        self.file_picker = panel;
        [panel setCanChooseFiles:YES];
        [panel setCanChooseDirectories:NO];

        if (allow_multiple_files == Web::HTML::AllowMultipleFiles::Yes) {
            [panel setAllowsMultipleSelection:YES];
            [panel setMessage:@"Select files"];
        } else {
            [panel setAllowsMultipleSelection:NO];
            [panel setMessage:@"Select file"];
        }

        NSMutableArray<UTType*>* accepted_file_filters = [NSMutableArray array];

        for (auto const& filter : accepted_file_types.filters) {
            filter.visit(
                [&](Web::HTML::FileFilter::FileType type) {
                    switch (type) {
                    case Web::HTML::FileFilter::FileType::Audio:
                        [accepted_file_filters addObject:UTTypeAudio];
                        break;
                    case Web::HTML::FileFilter::FileType::Image:
                        [accepted_file_filters addObject:UTTypeImage];
                        break;
                    case Web::HTML::FileFilter::FileType::Video:
                        [accepted_file_filters addObject:UTTypeVideo];
                        break;
                    }
                },
                [&](Web::HTML::FileFilter::MimeType const& filter) {
                    auto* ns_mime_type = Ladybird::utf16_string_to_ns_string(filter.value);

                    if (auto* ut_type = [UTType typeWithMIMEType:ns_mime_type]) {
                        [accepted_file_filters addObject:ut_type];
                    }
                },
                [&](Web::HTML::FileFilter::Extension const& filter) {
                    auto* ns_extension = Ladybird::utf16_string_to_ns_string(filter.value);

                    if (auto* ut_type = [UTType typeWithFilenameExtension:ns_extension]) {
                        [accepted_file_filters addObject:ut_type];
                    }
                });
        }

        // FIXME: Create an accessory view to allow selecting the active file filter.
        [panel setAllowedContentTypes:accepted_file_filters];
        [panel setAllowsOtherFileTypes:YES];

        [panel beginSheetModalForWindow:[self window]
                      completionHandler:^(NSInteger result) {
                          if (self.file_picker != panel)
                              return;
                          self.file_picker = nil;
                          Vector<Web::HTML::SelectedFile> selected_files;

                          auto create_selected_file = [&](NSString* ns_file_path) {
                              auto file_path = Ladybird::ns_string_to_byte_string(ns_file_path);

                              if (auto file = WebView::create_selected_file(file_path); file.is_error())
                                  warnln("Unable to open file {}: {}", file_path, file.error());
                              else
                                  selected_files.append(file.release_value());
                          };

                          if (result == NSModalResponseOK) {
                              for (NSURL* url : [panel URLs]) {
                                  create_selected_file([url path]);
                              }
                          }

                          m_web_view_bridge->file_picker_closed(move(selected_files));
                      }];
    };

    m_web_view_bridge->on_close_select_dropdown = [weak_self] {
        [weak_self.select_dropdown closeWithoutReporting];
    };

    m_web_view_bridge->on_request_context_menu = [weak_self](WebView::ContextMenuRequest request) {
        LadybirdWebView* self = weak_self;
        if (self == nil) {
            return;
        }
        auto* menu = [self contextMenuForRequest:request];
        auto* event = Ladybird::create_context_menu_mouse_event(self, request.widget_position);
        [NSMenu popUpContextMenu:menu withEvent:event forView:self];
    };

    m_web_view_bridge->on_request_select_dropdown = [weak_self](Gfx::IntRect select_rect, float item_font_size, Vector<Web::HTML::SelectItem> items) {
        LadybirdWebView* self = weak_self;
        if (self == nil) {
            return;
        }
        // A text field's <datalist> suggestions come the same way, on each key typed. They need a list that leaves the
        // keyboard with the field; a menu would take it.
        if (!items.is_empty() && items.first().has<Web::HTML::DataListSuggestion>()) {
            m_web_view_bridge->select_dropdown_closed({});
            return;
        }
        [self showSelectDropdown:items in:select_rect fontSize:item_font_size];
    };

    // The page changed the options while the menu is open.
    m_web_view_bridge->on_update_select_dropdown = [weak_self](Gfx::IntRect select_rect, float item_font_size, Vector<Web::HTML::SelectItem> items) {
        [weak_self showSelectDropdown:items in:select_rect fontSize:item_font_size];
    };

    // Passkeys: the user chooses the account or where to keep a new passkey. Security keys and phones are not offered:
    // their prompts stay unset, so Ladybird uses only the passkeys it keeps in the keychain.
    m_web_view_bridge->on_request_passkey_choice = [weak_self](WebView::PasskeyChoiceKind kind, String const& rp_id, Vector<Utf16String> const& options, WebView::PasskeyChoiceCallback on_choice) {
        LadybirdWebView* self = weak_self;
        if (self == nil) {
            on_choice({});
            return;
        }
        [self askForPasskeyChoice:kind site:Ladybird::string_to_ns_string(rp_id) options:options onChoice:move(on_choice)];
    };

    m_web_view_bridge->on_dismiss_passkey_prompt = [weak_self]() {
        [weak_self dismissPasskeyPrompt];
    };

    // A form that failed validation tells the user what to fix, in a popover below the invalid field.
    m_web_view_bridge->on_show_validation_message = [weak_self](Gfx::IntPoint position, Utf16String const& message) {
        LadybirdWebView* self = weak_self;
        if (self == nil || [self window] == nil || ![[self window] isKeyWindow] || message.is_empty()) {
            return;
        }
        [self showValidationMessage:Ladybird::utf16_string_to_ns_string(message) at:Ladybird::gfx_point_to_ns_point(position)];
    };

    m_web_view_bridge->on_restore_window = [weak_self]() {
        LadybirdWebView* self = weak_self;
        if (self == nil) {
            return;
        }
        [[self window] setIsMiniaturized:NO];
        [[self window] orderFront:nil];
    };

    m_web_view_bridge->on_reposition_window = [weak_self](auto position) {
        LadybirdWebView* self = weak_self;
        if (self == nil) {
            return;
        }

        position = Ladybird::compute_origin_relative_to_window([self window], position);
        [[self window] setFrameOrigin:Ladybird::gfx_point_to_ns_point(position)];
    };

    m_web_view_bridge->on_resize_window = [weak_self](auto size) {
        LadybirdWebView* self = weak_self;
        if (self == nil) {
            return;
        }

        auto frame = [[self window] frame];
        frame.size = Ladybird::gfx_size_to_ns_size(size);
        [[self window] setFrame:frame display:YES];
    };

    m_web_view_bridge->on_maximize_window = [weak_self]() {
        LadybirdWebView* self = weak_self;
        if (self == nil) {
            return;
        }

        auto frame = [[[self window] screen] frame];
        [[self window] setFrame:frame display:YES];
    };

    m_web_view_bridge->on_minimize_window = [weak_self]() {
        LadybirdWebView* self = weak_self;
        if (self == nil) {
            return;
        }

        [[self window] setIsMiniaturized:YES];
    };

    m_web_view_bridge->on_fullscreen_window = [weak_self]() {
        LadybirdWebView* self = weak_self;
        if (self == nil) {
            return;
        }

        [self.observer onEnterFullscreenWindow];
    };

    m_web_view_bridge->on_exit_fullscreen_window = [weak_self]() {
        LadybirdWebView* self = weak_self;
        if (self == nil) {
            return;
        }

        [self.observer onExitFullscreenWindow];
    };

    m_web_view_bridge->on_page_background_color_change = [weak_self](auto color) {
        LadybirdWebView* self = weak_self;
        if (self == nil) {
            return;
        }
        self.layer.backgroundColor = [Ladybird::gfx_color_to_ns_color(color) CGColor];
    };

    m_web_view_bridge->on_find_in_page = [weak_self](auto current_match_index, auto const& total_match_count) {
        LadybirdWebView* self = weak_self;
        if (self == nil) {
            return;
        }
        [self.observer onFindInPageResult:current_match_index + 1
                          totalMatchCount:total_match_count];
    };

    m_web_view_bridge->on_tab_indicator_change = [weak_self](WebView::TabIndicator indicator, bool visible) {
        LadybirdWebView* self = weak_self;
        if (self == nil) {
            return;
        }
        if (indicator == WebView::TabIndicator::PlayingAudio)
            [self.observer onAudioPlayStateChange:visible];
    };

    m_web_view_bridge->on_screen_wake_lock_state_changed = [weak_self](auto wake_lock_state) {
        LadybirdWebView* self = weak_self;
        if (self == nil) {
            return;
        }

        switch (wake_lock_state) {
        case Web::ScreenWakeLockState::Released:
            self->m_screen_display_sleep_inhibitor.clear();
            break;
        case Web::ScreenWakeLockState::Acquired:
            if (self->m_screen_display_sleep_inhibitor.has_value())
                break;
            // Ladybird logs a failure to keep the display awake rather than reporting it.
            self->m_screen_display_sleep_inhibitor = WakeLock::DisplaySleepInhibitor::create("Ladybird Content"sv);
            break;
        }
    };
}

- (void)handleCurrentKeyDownEvent:(BOOL)shouldInsertText
{
    if (!self.current_key_down_event)
        return;

    if (m_web_view_bridge->is_node_picker_active()) {
        self.current_key_down_event = nil;
        return;
    }

    auto key_event = Ladybird::ns_event_to_key_event(Web::KeyEvent::Type::KeyDown, self.current_key_down_event, shouldInsertText);
    m_web_view_bridge->enqueue_input_event(move(key_event));

    self.current_key_down_event = nil;
}

- (void)showSelectDropdown:(Vector<Web::HTML::SelectItem> const&)items in:(Gfx::IntRect)selectRect fontSize:(float)fontSize
{
    // AppKit may still be tracking the menu this one replaces.
    [self.select_dropdown closeWithoutReporting];
    SelectDropdown* dropdown = [[SelectDropdown alloc] init];
    self.select_dropdown = dropdown;
    dropdown.menu.font = [NSFont menuFontOfSize:fontSize];
    __weak LadybirdWebView* weak_self = self;
    __weak SelectDropdown* weak_dropdown = dropdown;
    [dropdown setOnClosed:[weak_self, weak_dropdown](Optional<u32> const& selected_item_id) {
        LadybirdWebView* self = weak_self;
        if (self != nil && self.select_dropdown == weak_dropdown)
            self->m_web_view_bridge->select_dropdown_closed(selected_item_id);
    }];
    // The menu opens below the element: its corner is in the view's points, its size in device pixels.
    auto scale = m_web_view_bridge->inverse_device_pixel_ratio();
    auto position = selectRect.location().translated(0, round_to<int>(selectRect.height() * scale));
    auto* event = Ladybird::create_context_menu_mouse_event(self, position);
    [dropdown openWithEvent:event forView:self minimumWidth:round_to<int>(selectRect.width() * scale) items:items];
}

// A page in full screen hides the address: the person must see which site asks.
- (void)leaveFullscreenToAsk
{
    if (m_web_view_bridge->is_fullscreen() == Web::ViewportIsFullscreen::Yes)
        m_web_view_bridge->exit_fullscreen();
}

// Each takes down what the view shows for the page, with no answer.
- (void)withdrawDialog
{
    auto* dialog = self.dialog;
    if (dialog == nil)
        return;
    self.dialog = nil;
    [[self window] endSheet:[dialog window] returnCode:NSModalResponseCancel];
}

- (void)withdrawFilePicker
{
    auto* file_picker = self.file_picker;
    if (file_picker == nil)
        return;
    self.file_picker = nil;
    [[self window] endSheet:file_picker returnCode:NSModalResponseCancel];
}

- (void)withdrawColorPicker
{
    if (s_color_panel_owner != self)
        return;
    [self releaseColorPanel];
    [[NSColorPanel sharedColorPanel] orderOut:nil];
}

- (void)releaseColorPanel
{
    auto* color_panel = [NSColorPanel sharedColorPanel];
    s_color_panel_owner = nil;
    [[NSNotificationCenter defaultCenter] removeObserver:self name:NSWindowWillCloseNotification object:color_panel];
    [color_panel setTarget:nil];
    [color_panel setAction:nil];
}

- (void)finishColorPicker
{
    [self releaseColorPanel];
    m_web_view_bridge->color_picker_update(m_color_picker_id, Ladybird::ns_color_to_gfx_color([NSColorPanel sharedColorPanel].color), Web::HTML::ColorPickerUpdateState::Closed);
}

- (void)colorPickerUpdate:(NSColorPanel*)colorPanel
{
    m_web_view_bridge->color_picker_update(m_color_picker_id, Ladybird::ns_color_to_gfx_color(colorPanel.color), Web::HTML::ColorPickerUpdateState::Update);
}

- (void)colorPickerClosed:(NSNotification*)notification
{
    if (s_color_panel_owner == self)
        [self finishColorPicker];
}

#pragma mark - Context menus

static void copy_text_to_pasteboard(NSString* text)
{
    if ([text length] == 0)
        return;
    auto* pasteboard = [NSPasteboard generalPasteboard];
    [pasteboard clearContents];
    [pasteboard setString:text forType:NSPasteboardTypeString];
}

// What Ladybird's own UI offers for what was clicked (UI/Qt/ContextMenus.cpp), as an AppKit menu.
- (NSMenu*)contextMenuForRequest:(WebView::ContextMenuRequest const&)request
{
    auto* menu = [[NSMenu alloc] initWithTitle:@""];
    [menu setAutoenablesItems:NO];

    __weak LadybirdWebView* weak_self = self;
    auto add_item = [&](NSString* title, BOOL enabled, void (^handler)(Ladybird::WebViewBridge&)) {
        // NB: A block made in a lambda that takes weak_self by reference would keep a reference to this method's
        //     variable, which is gone by the time the item is chosen; the block gets a copy of its own.
        __weak LadybirdWebView* item_view = weak_self;
        auto* action = [[LadybirdMenuAction alloc] init];
        action.handler = ^{
            LadybirdWebView* self = item_view;
            if (self != nil)
                handler(*self->m_web_view_bridge);
        };
        auto* item = [[NSMenuItem alloc] initWithTitle:title action:@selector(perform:) keyEquivalent:@""];
        [item setTarget:action];
        [item setRepresentedObject:action];
        [item setEnabled:enabled];
        [menu addItem:item];
        return item;
    };
    auto add_separator = [&]() {
        if ([menu numberOfItems] > 0 && ![[menu itemAtIndex:[menu numberOfItems] - 1] isSeparatorItem])
            [menu addItem:[NSMenuItem separatorItem]];
    };

    auto add_spelling = [&]() {
        if (!request.misspelled_word.has_value())
            return;
        for (auto const& guess : request.spelling_guesses) {
            auto replacement = guess;
            add_item(Ladybird::utf16_string_to_ns_string(guess), YES, ^(Ladybird::WebViewBridge& view) {
                view.replace_context_menu_misspelling(replacement);
            });
        }
        if (request.spelling_guesses.is_empty())
            add_item(@"No Guesses Found", NO, ^(Ladybird::WebViewBridge&) { });
        add_separator();
        auto word = *request.misspelled_word;
        add_item(@"Ignore Spelling", YES, ^(Ladybird::WebViewBridge& view) { view.ignore_misspelling(word); });
        add_item(@"Learn Spelling", YES, ^(Ladybird::WebViewBridge& view) { view.learn_misspelling(word); });
        add_separator();
    };

    auto add_look_up = [&]() {
        if (!request.dictionary_lookup.has_value())
            return;
        auto lookup = *request.dictionary_lookup;
        auto position = request.dictionary_lookup_position;
        add_item(@"Look Up", YES, ^(Ladybird::WebViewBridge& view) {
            if (view.on_request_dictionary_lookup)
                view.on_request_dictionary_lookup(lookup, position);
        });
    };

    auto add_text_editing = [&](bool has_selected_text) {
        if (request.is_editable) {
            add_item(@"Cut", has_selected_text, ^(Ladybird::WebViewBridge& view) { view.cut_selection(); });
        }
        if (request.is_editable || has_selected_text) {
            add_item(@"Copy", has_selected_text, ^(Ladybird::WebViewBridge& view) { view.copy_selection(); });
        }
        if (request.is_editable) {
            add_item(@"Paste", YES, ^(Ladybird::WebViewBridge& view) { view.paste_from_clipboard(Web::Clipboard::PasteMode::AllMimeTypes); });
            add_item(@"Paste and Match Style", YES, ^(Ladybird::WebViewBridge& view) { view.paste_from_clipboard(Web::Clipboard::PasteMode::PlainTextOnly); });
            add_item(@"Select All", YES, ^(Ladybird::WebViewBridge& view) { view.select_all(); });
        }
    };

    auto add_navigation_item = [&](NSString* title, WebView::ContextMenuNavigationTarget target, WebView::ContextMenuNavigationAction action) {
        // A copy for the block, as in add_item.
        auto menu_id = request.id;
        add_item(title, YES, ^(Ladybird::WebViewBridge& view) { view.do_context_menu_navigation_action(menu_id, target, action); });
    };

    auto add_link = [&](URL::URL const& url) {
        add_navigation_item(@"Open Link in New Tab", WebView::ContextMenuNavigationTarget::Link, WebView::ContextMenuNavigationAction::OpenInNewTab);
        add_separator();
        auto* url_string = Ladybird::string_to_ns_string(url.serialize());
        add_item(@"Copy Link", YES, ^(Ladybird::WebViewBridge&) { copy_text_to_pasteboard(url_string); });
        add_navigation_item(@"Download Linked File", WebView::ContextMenuNavigationTarget::Link, WebView::ContextMenuNavigationAction::Download);
    };

    auto add_inspect_element = [&]() {
        if (!request.can_inspect_element)
            return;
        add_separator();
        add_item(@"Inspect Element", YES, ^(Ladybird::WebViewBridge& view) { view.inspect_context_menu_element(); });
    };

    switch (request.kind) {
    case WebView::ContextMenuKind::Page: {
        add_spelling();
        add_look_up();
        add_separator();
        if (!request.selected_text.has_value() && !request.is_editable) {
            add_item(@"Back", m_web_view_bridge->can_navigate_back(), ^(Ladybird::WebViewBridge& view) { view.traverse_the_history_by_delta(-1); });
            add_item(@"Forward", m_web_view_bridge->can_navigate_forward(), ^(Ladybird::WebViewBridge& view) { view.traverse_the_history_by_delta(1); });
            add_item(@"Reload", YES, ^(Ladybird::WebViewBridge& view) { view.reload(); });
            add_separator();
        }
        add_text_editing(request.selected_text.has_value());
        add_inspect_element();
        break;
    }
    case WebView::ContextMenuKind::Link:
        if (request.selected_text.has_value()) {
            add_look_up();
            add_separator();
            add_text_editing(true);
            add_separator();
        }
        if (request.link_url.has_value())
            add_link(*request.link_url);
        add_inspect_element();
        break;
    case WebView::ContextMenuKind::Image: {
        if (request.link_url.has_value()) {
            add_link(*request.link_url);
            add_separator();
        }
        if (request.resource_url.has_value()) {
            add_navigation_item(@"Open Image in New Tab", WebView::ContextMenuNavigationTarget::Resource, WebView::ContextMenuNavigationAction::OpenInNewTab);
            add_separator();
            // The page copies the image's pixels to the clipboard when asked.
            add_item(@"Copy Image", request.image_can_be_copied, ^(Ladybird::WebViewBridge& view) { view.copy_context_menu_image(); });
            auto* url_string = Ladybird::string_to_ns_string(request.resource_url->serialize());
            add_item(@"Copy Image Address", YES, ^(Ladybird::WebViewBridge&) { copy_text_to_pasteboard(url_string); });
            add_navigation_item(@"Save Image As…", WebView::ContextMenuNavigationTarget::Resource, WebView::ContextMenuNavigationAction::SaveAs);
        }
        add_inspect_element();
        break;
    }
    case WebView::ContextMenuKind::Media: {
        if (!request.media.has_value())
            break;
        auto const& media = *request.media;
        auto add_media_item = [&](NSString* title, WebView::ContextMenuMediaAction action) {
            return add_item(title, YES, ^(Ladybird::WebViewBridge& view) { view.do_context_menu_media_action(action); });
        };
        add_media_item(media.is_playing ? @"Pause" : @"Play", WebView::ContextMenuMediaAction::TogglePlay);
        add_media_item(media.is_muted ? @"Unmute" : @"Mute", WebView::ContextMenuMediaAction::ToggleMute);
        add_media_item(media.has_user_agent_controls ? @"Hide Controls" : @"Show Controls", WebView::ContextMenuMediaAction::ToggleControls);
        [add_media_item(@"Loop", WebView::ContextMenuMediaAction::ToggleLoop) setState:media.is_looping ? NSControlStateValueOn : NSControlStateValueOff];
        if (media.playback_rate.has_value()) {
            auto* speed_menu = [[NSMenu alloc] initWithTitle:@"Playback Speed"];
            for (double rate : { 0.5, 0.75, 1.0, 1.25, 1.5, 2.0 }) {
                auto* title = rate == 1.0 ? @"Normal" : [NSString stringWithFormat:@"%g×", rate];
                auto* item = add_item(title, YES, ^(Ladybird::WebViewBridge& view) { view.set_context_menu_media_playback_rate(rate); });
                [item setState:*media.playback_rate == rate ? NSControlStateValueOn : NSControlStateValueOff];
                [menu removeItem:item];
                [speed_menu addItem:item];
            }
            auto* speed_item = [[NSMenuItem alloc] initWithTitle:@"Playback Speed" action:nil keyEquivalent:@""];
            [speed_item setSubmenu:speed_menu];
            [menu addItem:speed_item];
        }
        if (media.is_video) {
            add_separator();
            add_media_item(media.is_fullscreen ? @"Exit Full Screen" : @"Full Screen", WebView::ContextMenuMediaAction::ToggleFullscreen);
        }
        add_inspect_element();
        break;
    }
    }

    while ([menu numberOfItems] > 0 && [[menu itemAtIndex:[menu numberOfItems] - 1] isSeparatorItem])
        [menu removeItemAtIndex:[menu numberOfItems] - 1];
    return menu;
}

#pragma mark - Properties

- (NSTextField*)status_label
{
    if (!_status_label) {
        _status_label = [NSTextField labelWithString:@""];
        [_status_label setDrawsBackground:YES];
        [_status_label setBordered:YES];
        [_status_label setHidden:YES];

        if (_crash_overlay != nil)
            [self addSubview:_status_label positioned:NSWindowBelow relativeTo:_crash_overlay];
        else
            [self addSubview:_status_label];
    }

    return _status_label;
}

// Sad-page glyph, stroked from 17.5x21.5 source coordinates at 64px tall.
static NSImage* crash_overlay_icon()
{
    static NSImage* icon;
    static dispatch_once_t once;
    dispatch_once(&once, ^{
        icon = [NSImage imageWithSize:NSMakeSize(52, 64)
                              flipped:YES
                       drawingHandler:^BOOL(NSRect destination) {
                           auto* transform = [NSAffineTransform transform];
                           [transform scaleXBy:destination.size.width / 17.5 yBy:destination.size.height / 21.5];

                           auto* page_outline = [NSBezierPath bezierPath];
                           [page_outline moveToPoint:NSMakePoint(11.75, 0.75)];
                           [page_outline lineToPoint:NSMakePoint(2.75, 0.75)];
                           [page_outline curveToPoint:NSMakePoint(0.75, 2.75) controlPoint1:NSMakePoint(1.65, 0.75) controlPoint2:NSMakePoint(0.75, 1.65)];
                           [page_outline lineToPoint:NSMakePoint(0.75, 18.75)];
                           [page_outline curveToPoint:NSMakePoint(2.75, 20.75) controlPoint1:NSMakePoint(0.75, 19.85) controlPoint2:NSMakePoint(1.65, 20.75)];
                           [page_outline lineToPoint:NSMakePoint(14.75, 20.75)];
                           [page_outline curveToPoint:NSMakePoint(16.75, 18.75) controlPoint1:NSMakePoint(15.85, 20.75) controlPoint2:NSMakePoint(16.75, 19.85)];
                           [page_outline lineToPoint:NSMakePoint(16.75, 5.75)];
                           [page_outline closePath];

                           auto* page_details = [NSBezierPath bezierPath];
                           [page_details moveToPoint:NSMakePoint(10.75, 0.75)];
                           [page_details lineToPoint:NSMakePoint(10.75, 4.75)];
                           [page_details curveToPoint:NSMakePoint(12.75, 6.75) controlPoint1:NSMakePoint(10.75, 5.85) controlPoint2:NSMakePoint(11.65, 6.75)];
                           [page_details lineToPoint:NSMakePoint(16.75, 6.75)];
                           [page_details moveToPoint:NSMakePoint(4.75, 9.75)];
                           [page_details lineToPoint:NSMakePoint(6.75, 11.75)];
                           [page_details moveToPoint:NSMakePoint(6.75, 9.75)];
                           [page_details lineToPoint:NSMakePoint(4.75, 11.75)];
                           [page_details moveToPoint:NSMakePoint(10.75, 9.75)];
                           [page_details lineToPoint:NSMakePoint(12.75, 11.75)];
                           [page_details moveToPoint:NSMakePoint(12.75, 9.75)];
                           [page_details lineToPoint:NSMakePoint(10.75, 11.75)];
                           [page_details moveToPoint:NSMakePoint(5.75, 16.75)];
                           [page_details curveToPoint:NSMakePoint(11.75, 16.75) controlPoint1:NSMakePoint(6.75, 14.08) controlPoint2:NSMakePoint(10.75, 14.08)];

                           for (NSBezierPath* path in @[ page_outline, page_details ]) {
                               [path transformUsingAffineTransform:transform];
                               [path setLineWidth:1.5 * destination.size.height / 21.5];
                               [path setLineCapStyle:NSLineCapStyleRound];
                               [path setLineJoinStyle:NSLineJoinStyleRound];
                               [[NSColor blackColor] setStroke];
                               [path stroke];
                           }
                           return YES;
                       }];
        [icon setTemplate:YES];
    });
    return icon;
}

- (NSBox*)crash_overlay
{
    if (!_crash_overlay) {
        auto* icon_view = [NSImageView imageViewWithImage:crash_overlay_icon()];
        [icon_view setContentTintColor:[NSColor labelColor]];

        auto* title = [NSTextField labelWithString:@"This tab crashed"];
        [title setFont:[NSFont boldSystemFontOfSize:24]];
        [title setAlignment:NSTextAlignmentCenter];
        [title setSelectable:YES];

        self.crash_overlay_url = [NSTextField labelWithString:@""];
        [self.crash_overlay_url setAlignment:NSTextAlignmentCenter];
        [self.crash_overlay_url setTextColor:[NSColor secondaryLabelColor]];
        [self.crash_overlay_url setLineBreakMode:NSLineBreakByTruncatingMiddle];
        [self.crash_overlay_url setSelectable:YES];
        [self.crash_overlay_url setContentCompressionResistancePriority:NSLayoutPriorityDefaultLow
                                                         forOrientation:NSLayoutConstraintOrientationHorizontal];

        auto* message = [NSTextField wrappingLabelWithString:@"This page crashed. Reload it to try again."];
        [message setAlignment:NSTextAlignmentCenter];
        [message setTextColor:[NSColor secondaryLabelColor]];

        auto* reload_button = [NSButton buttonWithTitle:@"Reload"
                                                 target:self
                                                 action:@selector(reloadFromCrashOverlay:)];
        [reload_button setKeyEquivalent:@"\r"];

        auto* stack = [NSStackView stackViewWithViews:@[ icon_view, title, self.crash_overlay_url, message, reload_button ]];
        [stack setOrientation:NSUserInterfaceLayoutOrientationVertical];
        [stack setAlignment:NSLayoutAttributeCenterX];
        [stack setSpacing:12];
        [stack setCustomSpacing:32 afterView:icon_view];
        [stack setCustomSpacing:16 afterView:title];
        [stack setCustomSpacing:24 afterView:message];
        if (WebView::CrashReport::is_supported()) {
            auto* reports_button = [NSButton buttonWithTitle:@"View crash reports"
                                                      target:self
                                                      action:@selector(showCrashReports:)];
            [stack addArrangedSubview:reports_button];
        }
        [stack setTranslatesAutoresizingMaskIntoConstraints:NO];

        _crash_overlay = [[NSBox alloc] init];
        [_crash_overlay setBoxType:NSBoxCustom];
        [_crash_overlay setBorderWidth:0];
        [_crash_overlay setFillColor:[NSColor windowBackgroundColor]];
        [_crash_overlay setTransparent:NO];
        [_crash_overlay setHidden:YES];

        [_crash_overlay addSubview:stack];
        [[stack centerXAnchor] constraintEqualToAnchor:[_crash_overlay centerXAnchor]].active = YES;
        [[stack centerYAnchor] constraintEqualToAnchor:[_crash_overlay centerYAnchor]].active = YES;
        [[stack widthAnchor] constraintLessThanOrEqualToAnchor:[_crash_overlay widthAnchor] constant:-40].active = YES;

        [_crash_overlay setFrame:[self bounds]];
        [_crash_overlay setAutoresizingMask:NSViewWidthSizable | NSViewHeightSizable];
        [self addSubview:_crash_overlay positioned:NSWindowAbove relativeTo:nil];
    }

    return _crash_overlay;
}

- (void)reloadFromCrashOverlay:(id)sender
{
    m_web_view_bridge->reload();
}

- (void)showCrashReports:(id)sender
{
    if (WebView::CrashReportStore::the().show_directory().is_error()) {
        auto* alert = [[NSAlert alloc] init];
        [alert setMessageText:@"Could not open the crash reports folder."];
        [alert beginSheetModalForWindow:[self window] completionHandler:nil];
    }
}

#pragma mark - NSView

- (CALayer*)makeBackingLayer
{
    if (!m_metal_device) {
        CALayer* layer = [LadybirdWebViewContentLayer layer];
        layer.contentsGravity = kCAGravityTopLeft;
        layer.backgroundColor = [Ladybird::gfx_color_to_ns_color(m_web_view_bridge->page_background_color()) CGColor];
        return layer;
    }

    CAMetalLayer* layer = [CAMetalLayer layer];
    layer.device = m_metal_device;
    layer.pixelFormat = MTLPixelFormatBGRA8Unorm;
    static auto* color_space = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
    layer.colorspace = color_space;
    layer.framebufferOnly = YES;
    layer.displaySyncEnabled = YES;
    layer.contentsGravity = kCAGravityTopLeft;
    layer.backgroundColor = [Ladybird::gfx_color_to_ns_color(m_web_view_bridge->page_background_color()) CGColor];
    return layer;
}

- (void)presentMetalFrame
{
    VERIFY(m_metal_device);

    auto paintable = m_web_view_bridge->paintable();
    if (!paintable.has_value())
        return;
    auto [shared_image_buffer, bitmap_size] = *paintable;
    VERIFY(shared_image_buffer);
    auto bitmap = shared_image_buffer->bitmap();

    CAMetalLayer* metal_layer = (CAMetalLayer*)self.layer;
    metal_layer.drawableSize = CGSizeMake(bitmap_size.width(), bitmap_size.height());
    metal_layer.contentsScale = m_web_view_bridge->device_pixel_ratio();

    id<CAMetalDrawable> drawable = [metal_layer nextDrawable];
    if (!drawable)
        return;

    MTLTextureDescriptor* desc = [MTLTextureDescriptor texture2DDescriptorWithPixelFormat:MTLPixelFormatBGRA8Unorm
                                                                                    width:bitmap->width()
                                                                                   height:bitmap->height()
                                                                                mipmapped:NO];
    desc.storageMode = MTLStorageModeShared;
    desc.usage = MTLTextureUsageShaderRead;
    id<MTLTexture> src_texture = [m_metal_device newTextureWithDescriptor:desc
                                                                iosurface:(IOSurfaceRef)shared_image_buffer->iosurface_handle().core_foundation_pointer()
                                                                    plane:0];

    id<MTLCommandBuffer> cmd_buf = [m_metal_queue commandBuffer];
    id<MTLBlitCommandEncoder> blit = [cmd_buf blitCommandEncoder];
    [blit copyFromTexture:src_texture
              sourceSlice:0
              sourceLevel:0
             sourceOrigin:MTLOriginMake(0, 0, 0)
               sourceSize:MTLSizeMake(bitmap_size.width(), bitmap_size.height(), 1)
                toTexture:drawable.texture
         destinationSlice:0
         destinationLevel:0
        destinationOrigin:MTLOriginMake(0, 0, 0)];
    [blit endEncoding];
    [cmd_buf presentDrawable:drawable];
    [cmd_buf commit];
}

- (void)viewWillStartLiveResize
{
    [super viewWillStartLiveResize];
    self.layerContentsPlacement = NSViewLayerContentsPlacementTopLeft;
}

- (void)viewDidEndLiveResize
{
    [super viewDidEndLiveResize];
    self.layerContentsPlacement = NSViewLayerContentsPlacementScaleAxesIndependently;
}

- (void)displayLayer:(CALayer*)layer
{
    VERIFY(!m_metal_device);

    auto paintable = m_web_view_bridge->paintable();
    if (!paintable.has_value()) {
        layer.contents = nil;
        return;
    }

    auto [shared_image_buffer, bitmap_size] = *paintable;
    VERIFY(shared_image_buffer);
    auto bitmap = shared_image_buffer->bitmap();

    VERIFY(bitmap->format() == Gfx::BitmapFormat::BGRA8888);

    static constexpr size_t BITS_PER_COMPONENT = 8;
    static constexpr size_t BITS_PER_PIXEL = 32;
    static auto* color_space = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);

    auto* provider = CGDataProviderCreateWithData(nil, bitmap->scanline_u8(0), bitmap->size_in_bytes(), nil);

    // Ideally, this would be NSBitmapImageRep, but the equivalent factory initWithBitmapDataPlanes: does
    // not seem to actually respect endianness. We need NSBitmapFormatThirtyTwoBitLittleEndian, but the
    // resulting image is always big endian. CGImageCreate actually does respect the endianness.
    auto* bitmap_image = CGImageCreate(
        bitmap_size.width(),
        bitmap_size.height(),
        BITS_PER_COMPONENT,
        BITS_PER_PIXEL,
        bitmap->pitch(),
        color_space,
        kCGBitmapByteOrder32Little | kCGImageAlphaFirst,
        provider,
        nil,
        NO,
        kCGRenderingIntentDefault);

    layer.contentsScale = m_web_view_bridge->device_pixel_ratio();
    layer.contents = (__bridge id)bitmap_image;

    CGDataProviderRelease(provider);
    CGImageRelease(bitmap_image);
}

- (void)viewDidMoveToWindow
{
    [super viewDidMoveToWindow];
    [self handleResize];

    auto window = Ladybird::ns_rect_to_gfx_rect([[self window] frame]);
    [self setWindowPosition:window.location()];
    [self setWindowSize:window.size()];
}

- (void)layout
{
    [super layout];
    [self handleResize];
}

- (void)viewDidChangeEffectiveAppearance
{
    m_web_view_bridge->update_palette();
}

- (BOOL)isFlipped
{
    // The origin of a NSScrollView is the lower-left corner, with the y-axis extending upwards. Instead,
    // we want the origin to be the top-left corner, with the y-axis extending downward.
    return YES;
}

- (void)quickLookWithEvent:(NSEvent*)event
{
    // Control-Command-D, the system's Look Up shortcut, arrives here as a key event, whose location means nothing; it
    // looks up the word under the mouse pointer.
    auto is_key_event = event.type == NSEventTypeKeyDown || event.type == NSEventTypeKeyUp || event.type == NSEventTypeFlagsChanged;
    auto location_in_window = (is_key_event || event.window != self.window) ? self.window.mouseLocationOutsideOfEventStream : event.locationInWindow;
    auto position = Ladybird::ns_point_to_gfx_point([self convertPoint:location_in_window fromView:nil]);
    if (!m_web_view_bridge->look_up_selected_text_at(position))
        [super quickLookWithEvent:event];
}

- (void)pressureChangeWithEvent:(NSEvent*)event
{
    auto stage = [event stage];
    if (m_last_pressure_stage == 1 && stage == 2) {
        auto* user_defaults = [NSUserDefaults standardUserDefaults];
        if ([user_defaults integerForKey:@"com.apple.trackpad.forceClick"] == 1)
            [self quickLookWithEvent:event];
    }

    m_last_pressure_stage = stage;
}

- (void)mouseExited:(NSEvent*)event
{
    if (m_web_view_bridge->is_node_picker_active()) {
        m_web_view_bridge->clear_node_picker();
        return;
    }

    Web::MouseEvent mouse_event {};
    mouse_event.type = Web::MouseEvent::Type::MouseLeave;
    m_web_view_bridge->enqueue_input_event(move(mouse_event));
}

#pragma mark - Pointer lock

- (void)lockPointer
{
    if (m_pointer_is_locked)
        return;
    // A view that is not taking input when the page asks does not take the pointer.
    auto* window = [self window];
    if (window == nil || ![window isKeyWindow] || [window firstResponder] != self || ![NSApp isActive] || [self isHiddenOrHasHiddenAncestor]) {
        m_web_view_bridge->exit_pointer_lock();
        return;
    }

    auto position = [self convertPoint:[window mouseLocationOutsideOfEventStream] fromView:nil];
    if (!NSPointInRect(position, [self bounds]))
        position = NSMakePoint(NSMidX([self bounds]), NSMidY([self bounds]));
    m_pointer_lock_position = position;
    m_pointer_is_locked = true;
    m_pointer_lock_hidden_cursor.emplace();
    // The cursor stays where it is however far the mouse moves, and AppKit still reports each move.
    CGAssociateMouseAndMouseCursorPosition(false);
    m_web_view_bridge->did_capture_pointer();
}

- (void)releasePointerFromLock
{
    if (!m_pointer_is_locked)
        return;
    m_pointer_is_locked = false;
    m_pointer_lock_hidden_cursor.clear();
    CGAssociateMouseAndMouseCursorPosition(true);
}

- (void)giveUpPointerLock:(NSNotification*)notification
{
    if (!m_pointer_is_locked)
        return;
    if ([notification.name isEqualToString:NSWindowDidResignKeyNotification] && notification.object != [self window])
        return;
    [self releasePointerFromLock];
    m_web_view_bridge->exit_pointer_lock();
}

- (void)viewWillMoveToWindow:(NSWindow*)window
{
    [super viewWillMoveToWindow:window];
    if (m_pointer_is_locked && window != [self window]) {
        [self releasePointerFromLock];
        m_web_view_bridge->exit_pointer_lock();
    }
}

// The pointer stays where it was locked, and a move tells the page how far the mouse went, in device pixels.
- (void)enqueueLockedPointerEvent:(Web::MouseEvent)mouse_event from:(NSEvent*)event
{
    mouse_event.position = Ladybird::ns_point_to_gfx_point(m_pointer_lock_position).to_type<Web::DevicePixels>();
    if (mouse_event.type == Web::MouseEvent::Type::MouseMove) {
        auto device_pixel_ratio = m_web_view_bridge->device_pixel_ratio();
        mouse_event.locked_pointer_movement = Gfx::FloatPoint { static_cast<float>(event.deltaX * device_pixel_ratio), static_cast<float>(event.deltaY * device_pixel_ratio) };
    }
    m_web_view_bridge->enqueue_input_event(move(mouse_event));
}

- (void)mouseMoved:(NSEvent*)event
{
    auto mouse_event = Ladybird::ns_event_to_mouse_event(Web::MouseEvent::Type::MouseMove, event, self, Web::UIEvents::MouseButton::None);
    if (m_pointer_is_locked) {
        [self enqueueLockedPointerEvent:move(mouse_event) from:event];
        return;
    }
    if (m_web_view_bridge->is_node_picker_active()) {
        m_web_view_bridge->node_picker_hover(node_picker_position_for(*m_web_view_bridge, mouse_event.position));
        return;
    }

    m_web_view_bridge->enqueue_input_event(move(mouse_event));
}

- (void)scrollWheel:(NSEvent*)event
{
    if (m_web_view_bridge->is_node_picker_active())
        return;

    auto mouse_event = Ladybird::ns_event_to_mouse_event(Web::MouseEvent::Type::MouseWheel, event, self, Web::UIEvents::MouseButton::Middle);
    m_web_view_bridge->enqueue_input_event(move(mouse_event));
}

- (void)mouseDown:(NSEvent*)event
{
    [[self window] makeFirstResponder:self];

    auto mouse_event = Ladybird::ns_event_to_mouse_event(Web::MouseEvent::Type::MouseDown, event, self, Web::UIEvents::MouseButton::Primary);
    if (m_pointer_is_locked) {
        [self enqueueLockedPointerEvent:move(mouse_event) from:event];
        return;
    }
    if (m_web_view_bridge->is_node_picker_active()) {
        if ((event.modifierFlags & NSEventModifierFlagCommand) != 0)
            m_web_view_bridge->node_picker_preview(node_picker_position_for(*m_web_view_bridge, mouse_event.position));
        else
            m_web_view_bridge->node_picker_pick(node_picker_position_for(*m_web_view_bridge, mouse_event.position));
        return;
    }

    m_web_view_bridge->enqueue_input_event(move(mouse_event));
}

- (void)mouseUp:(NSEvent*)event
{
    if (m_web_view_bridge->is_node_picker_active())
        return;

    auto mouse_event = Ladybird::ns_event_to_mouse_event(Web::MouseEvent::Type::MouseUp, event, self, Web::UIEvents::MouseButton::Primary);
    if (m_pointer_is_locked) {
        [self enqueueLockedPointerEvent:move(mouse_event) from:event];
        return;
    }
    m_web_view_bridge->enqueue_input_event(move(mouse_event));
}

- (void)mouseDragged:(NSEvent*)event
{
    if (m_web_view_bridge->is_node_picker_active())
        return;

    auto mouse_event = Ladybird::ns_event_to_mouse_event(Web::MouseEvent::Type::MouseMove, event, self, Web::UIEvents::MouseButton::Primary);
    if (m_pointer_is_locked) {
        [self enqueueLockedPointerEvent:move(mouse_event) from:event];
        return;
    }
    m_web_view_bridge->enqueue_input_event(move(mouse_event));
}

- (void)rightMouseDown:(NSEvent*)event
{
    [[self window] makeFirstResponder:self];

    if (m_web_view_bridge->is_node_picker_active())
        return;

    auto mouse_event = Ladybird::ns_event_to_mouse_event(Web::MouseEvent::Type::MouseDown, event, self, Web::UIEvents::MouseButton::Secondary);
    if (m_pointer_is_locked) {
        [self enqueueLockedPointerEvent:move(mouse_event) from:event];
        return;
    }
    m_web_view_bridge->enqueue_input_event(move(mouse_event));
}

- (void)rightMouseUp:(NSEvent*)event
{
    if (m_web_view_bridge->is_node_picker_active())
        return;

    auto mouse_event = Ladybird::ns_event_to_mouse_event(Web::MouseEvent::Type::MouseUp, event, self, Web::UIEvents::MouseButton::Secondary);
    if (m_pointer_is_locked) {
        [self enqueueLockedPointerEvent:move(mouse_event) from:event];
        return;
    }
    m_web_view_bridge->enqueue_input_event(move(mouse_event));
}

- (void)rightMouseDragged:(NSEvent*)event
{
    if (m_web_view_bridge->is_node_picker_active())
        return;

    auto mouse_event = Ladybird::ns_event_to_mouse_event(Web::MouseEvent::Type::MouseMove, event, self, Web::UIEvents::MouseButton::Secondary);
    if (m_pointer_is_locked) {
        [self enqueueLockedPointerEvent:move(mouse_event) from:event];
        return;
    }
    m_web_view_bridge->enqueue_input_event(move(mouse_event));
}

- (void)otherMouseDown:(NSEvent*)event
{
    if (event.buttonNumber != 2)
        return;

    [[self window] makeFirstResponder:self];

    if (m_web_view_bridge->is_node_picker_active())
        return;

    auto mouse_event = Ladybird::ns_event_to_mouse_event(Web::MouseEvent::Type::MouseDown, event, self, Web::UIEvents::MouseButton::Middle);
    if (m_pointer_is_locked) {
        [self enqueueLockedPointerEvent:move(mouse_event) from:event];
        return;
    }
    m_web_view_bridge->enqueue_input_event(move(mouse_event));
}

- (void)otherMouseUp:(NSEvent*)event
{
    if (event.buttonNumber != 2)
        return;

    if (m_web_view_bridge->is_node_picker_active())
        return;

    auto mouse_event = Ladybird::ns_event_to_mouse_event(Web::MouseEvent::Type::MouseUp, event, self, Web::UIEvents::MouseButton::Middle);
    if (m_pointer_is_locked) {
        [self enqueueLockedPointerEvent:move(mouse_event) from:event];
        return;
    }
    m_web_view_bridge->enqueue_input_event(move(mouse_event));
}

- (void)otherMouseDragged:(NSEvent*)event
{
    if (event.buttonNumber != 2)
        return;

    if (m_web_view_bridge->is_node_picker_active())
        return;

    auto mouse_event = Ladybird::ns_event_to_mouse_event(Web::MouseEvent::Type::MouseMove, event, self, Web::UIEvents::MouseButton::Middle);
    if (m_pointer_is_locked) {
        [self enqueueLockedPointerEvent:move(mouse_event) from:event];
        return;
    }
    m_web_view_bridge->enqueue_input_event(move(mouse_event));
}

- (BOOL)performKeyEquivalent:(NSEvent*)event
{
    if ([event window] != [self window]) {
        return NO;
    }
    if ([[self window] firstResponder] != self) {
        return NO;
    }
    if (self.event_being_redispatched == event) {
        return NO;
    }
    if (is_browser_reserved_key_equivalent(event)) {
        return NO;
    }

    [self keyDown:event];
    return YES;
}

- (void)keyDown:(NSEvent*)event
{
    if (self.event_being_redispatched == event) {
        return;
    }

    if (m_web_view_bridge->is_node_picker_active()) {
        auto key_event = Ladybird::ns_event_to_key_event(Web::KeyEvent::Type::KeyDown, event);
        if (key_event.key == Web::UIEvents::KeyCode::Key_Escape)
            m_web_view_bridge->node_picker_cancel();
        return;
    }

    auto key_event = Ladybird::ns_event_to_key_event(Web::KeyEvent::Type::KeyDown, event);
    if (key_event.key == Web::UIEvents::KeyCode::Key_Escape && key_event.modifiers == Web::UIEvents::KeyModifier::Mod_None && m_web_view_bridge->is_loading()) {
        m_web_view_bridge->stop_loading();
        return;
    }

    self.current_key_down_event = event;
    [self interpretKeyEvents:@[ event ]];
}

- (void)keyUp:(NSEvent*)event
{
    if (self.event_being_redispatched == event) {
        return;
    }

    if (m_web_view_bridge->is_node_picker_active())
        return;

    auto key_event = Ladybird::ns_event_to_key_event(Web::KeyEvent::Type::KeyUp, event);
    m_web_view_bridge->enqueue_input_event(move(key_event));
}

- (void)flagsChanged:(NSEvent*)event
{
    if (self.event_being_redispatched == event) {
        return;
    }

    if (m_web_view_bridge->is_node_picker_active()) {
        m_modifier_flags = event.modifierFlags;
        return;
    }

    auto enqueue_event_if_needed = [&](auto flag) {
        auto is_flag_set = [&](auto flags) { return (flags & flag) != 0; };
        Web::KeyEvent::Type type;

        if (is_flag_set(event.modifierFlags) && !is_flag_set(m_modifier_flags)) {
            type = Web::KeyEvent::Type::KeyDown;
        } else if (!is_flag_set(event.modifierFlags) && is_flag_set(m_modifier_flags)) {
            type = Web::KeyEvent::Type::KeyUp;
        } else {
            return;
        }

        auto key_event = Ladybird::ns_event_to_key_event(type, event);
        m_web_view_bridge->enqueue_input_event(move(key_event));
    };

    enqueue_event_if_needed(NSEventModifierFlagShift);
    enqueue_event_if_needed(NSEventModifierFlagControl);
    enqueue_event_if_needed(NSEventModifierFlagOption);
    enqueue_event_if_needed(NSEventModifierFlagCommand);

    m_modifier_flags = event.modifierFlags;
}

- (void)cursorUpdate:(NSEvent*)event
{
    // The NSApp will override the custom cursor set from on_cursor_change when the view hierarchy changes in some way
    // (such as when we show self.status_label on link hover). Overriding this method with an empty implementation will
    // prevent this from happening. See: https://stackoverflow.com/a/20197686
}

- (BOOL)canBecomeKeyView
{
    return YES;
}

#pragma mark - NSResponder

- (BOOL)acceptsFirstResponder
{
    return YES;
}

#pragma mark - NSTextInputClient

- (void)insertText:(id)string replacementRange:(NSRange)replacementRange
{
    // macOS calls this for both regular typing (the typed character routed through interpretKeyEvents:) and for CJK
    // input methods committing a composition.
    //
    // For regular typing, the original NSEvent in current_key_down_event has the same character. Forward the NSEvent —
    // so JS sees keydown/keypress/input events (the existing path). For IME commits, the committed text differs from
    // the trigger key (or there is no current event) — so, route the committed text directly into the focused element.
    NSString* committed = [string isKindOfClass:[NSAttributedString class]] ? [(NSAttributedString*)string string] : (NSString*)string;
    NSEvent* event = self.current_key_down_event;
    bool matches_current_key_event = event && committed.length > 0 && [committed isEqualToString:event.characters];
    bool has_marked_text = self.marked_text_length > 0;
    if ((!matches_current_key_event && committed.length > 0) || has_marked_text) {
        auto utf8 = ByteString { committed.length > 0 ? [committed UTF8String] : "" };
        m_web_view_bridge->commit_text_from_input_method(Utf16String::from_utf8(utf8));
        self.marked_text_length = 0;
        self.current_key_down_event = nil;
        return;
    }
    [self handleCurrentKeyDownEvent:YES];
}

- (void)doCommandBySelector:(SEL)selector
{
    [self handleCurrentKeyDownEvent:NO];
}

- (BOOL)hasMarkedText
{
    return self.marked_text_length > 0;
}

- (NSRange)markedRange
{
    return self.marked_text_length > 0 ? NSMakeRange(0, self.marked_text_length) : NSMakeRange(NSNotFound, 0);
}

- (NSRange)selectedRange
{
    // We present the input method with a virtual text model whose marked text occupies [0, marked_text_length) with
    // the caret at its end; keep selectedRange consistent with markedRange, so the IME's range bookkeeping is coherent.
    return NSMakeRange(self.marked_text_length, 0);
}

- (void)setMarkedText:(id)string selectedRange:(NSRange)selectedRange replacementRange:(NSRange)replacementRange
{
    // Called by the input method as the user types each composing character. We present inline preedit by inserting the
    // marked text into the focused editable. LibWeb owns the marked-text range and replaces the previous preedit on
    // each subsequent setMarkedText, or on commit (insertText) or abort (unmarkText). We keep marked_text_length only
    // to answer the NSTextInputClient range queries (markedRange/selectedRange/hasMarkedText).
    NSString* preedit = [string isKindOfClass:[NSAttributedString class]] ? [(NSAttributedString*)string string] : (NSString*)string;
    auto utf8 = ByteString { preedit.length > 0 ? [preedit UTF8String] : "" };
    m_web_view_bridge->set_marked_text_from_input_method(Utf16String::from_utf8(utf8));
    self.marked_text_length = preedit.length;
}

- (void)unmarkText
{
    // Per the NSTextInputClient contract, unmarkText finalizes (commits) the marked text in place. Tell LibWeb to end
    // the composition — keeping the inserted text, and forgetting our marked-text length.
    m_web_view_bridge->unmark_text_from_input_method();
    self.marked_text_length = 0;
}

- (void)inputSourceDidChange:(NSNotification*)notification
{
    // When the keyboard input source changes mid-composition, the input method may not send a commit/abort callback for
    // our pending preedit. Finalize it in place: end the composition in LibWeb (keeping the text), and forget the
    // marked-text length — so a later composition doesn't replace the wrong characters.
    (void)notification;
    m_web_view_bridge->unmark_text_from_input_method();
    self.marked_text_length = 0;
}

- (NSArray<NSAttributedStringKey>*)validAttributesForMarkedText
{
    return @[];
}

- (NSAttributedString*)attributedSubstringForProposedRange:(NSRange)range actualRange:(NSRangePointer)actualRange
{
    return nil;
}

- (NSUInteger)characterIndexForPoint:(NSPoint)point
{
    return NSNotFound;
}

- (NSRect)firstRectForCharacterRange:(NSRange)range actualRange:(NSRangePointer)actualRange
{
    // Tells macOS where to anchor IME overlays (candidate window, accent menu, etc.). Otherwise, without this, the
    // overlays appear in the bottom-left corner of the screen — since NSZeroRect anchors at screen origin.
    auto caret_rect = m_web_view_bridge->input_method_state().caret_rect;
    if (!caret_rect.has_value())
        return NSZeroRect;

    auto dpr = m_web_view_bridge->device_pixel_ratio();
    NSRect view_rect = NSMakeRect(
        caret_rect->x().value() / dpr,
        caret_rect->y().value() / dpr,
        caret_rect->width().value() / dpr,
        caret_rect->height().value() / dpr);

    // Convert: view coords (flipped, top-left origin) → window coords → screen coords.
    NSRect window_rect = [self convertRect:view_rect toView:nil];
    return [[self window] convertRectToScreen:window_rect];
}

#pragma mark - NSDraggingDestination

- (NSDragOperation)draggingEntered:(id<NSDraggingInfo>)event
{
    auto drag_event = Ladybird::ns_event_to_drag_event(Web::DragEvent::Type::DragStart, event, self);
    m_web_view_bridge->enqueue_input_event(move(drag_event));

    return NSDragOperationCopy;
}

- (NSDragOperation)draggingUpdated:(id<NSDraggingInfo>)event
{
    auto drag_event = Ladybird::ns_event_to_drag_event(Web::DragEvent::Type::DragMove, event, self);
    m_web_view_bridge->enqueue_input_event(move(drag_event));

    return NSDragOperationCopy;
}

- (void)draggingExited:(id<NSDraggingInfo>)event
{
    auto drag_event = Ladybird::ns_event_to_drag_event(Web::DragEvent::Type::DragEnd, event, self);
    m_web_view_bridge->enqueue_input_event(move(drag_event));
}

- (BOOL)performDragOperation:(id<NSDraggingInfo>)event
{
    auto drag_event = Ladybird::ns_event_to_drag_event(Web::DragEvent::Type::Drop, event, self);
    m_web_view_bridge->enqueue_input_event(move(drag_event));

    return YES;
}

- (BOOL)wantsPeriodicDraggingUpdates
{
    return NO;
}

- (void)onPinch:(NSMagnificationGestureRecognizer*)recognizer
{
    switch (recognizer.state) {
    case NSGestureRecognizerStateBegan:
        recognizer.magnification = 0;
        return;
    case NSGestureRecognizerStateChanged:
        break;
    case NSGestureRecognizerStateEnded:
    case NSGestureRecognizerStateCancelled:
        recognizer.magnification = 0;
        return;
    default:
        return;
    }

    auto scale_delta = recognizer.magnification;
    recognizer.magnification = 0;

    NSPoint point = [recognizer locationInView:self];
    Web::PinchEvent pinch_event;
    pinch_event.position = Ladybird::ns_point_to_gfx_point(point).to_type<Web::DevicePixels>() * m_web_view_bridge->device_pixel_ratio();
    pinch_event.modifiers = Ladybird::ns_modifiers_to_key_modifiers([NSEvent modifierFlags]);
    pinch_event.scale_delta = scale_delta;
    m_web_view_bridge->enqueue_input_event(move(pinch_event));
}

@end
