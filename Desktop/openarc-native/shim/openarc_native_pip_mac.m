// Picture in Picture: the engine's video window and the shell's controls over it. The engine posts
// `OpenArcPictureInPictureStateDidChange` on its window and takes `OpenArcPictureInPictureCommand` there
// (docs/picture-in-picture.md); the controls are a GPUI window this file keeps over the video's, moving with it.

#import <Cocoa/Cocoa.h>
#import <QuartzCore/QuartzCore.h>
#import <objc/runtime.h>

typedef struct oa_native_pip_state {
  bool visible;
  bool closed;
  bool playing;
  bool ended;
  bool play_pause;
  bool playback_controls;
  bool live;
  bool muted;
  bool mute_control;
  bool previous_track;
  bool next_track;
  bool skip_ad;
  bool microphone;
  bool microphone_muted;
  bool camera;
  bool camera_on;
  bool hang_up;
  bool title_required;
  bool prompt_shown;
  bool has_volume;
  double position;
  double duration;
  double rate;
  double volume;
  /// Seconds since the engine took `position`.
  double position_age;
  double natural_width;
  double natural_height;
  const char* source_title;
} oa_native_pip_state;

typedef void (*oa_native_pip_callback)(void* context, uintptr_t window, const oa_native_pip_state* state);

static NSString* const kStateNotification = @"OpenArcPictureInPictureStateDidChange";
static NSString* const kCommandNotification = @"OpenArcPictureInPictureCommand";
static const CGFloat kCornerRadius = 6;

static oa_native_pip_callback g_callback;
static void* g_context;
static id g_observer;
/// The engine's video windows seen so far, which the shell names by address.
static NSHashTable<NSWindow*>* g_windows;
/// The controls' window over each video window, and the observers keeping it on the video.
static NSMapTable<NSWindow*, NSWindow*>* g_overlays;
static NSMapTable<NSWindow*, NSArray*>* g_frame_observers;

static NSWindow* VideoWindow(uintptr_t address) {
  for (NSWindow* window in g_windows) {
    if ((uintptr_t)(__bridge void*)window == address) {
      return window;
    }
  }
  return nil;
}

static bool Flag(NSDictionary* info, NSString* key, bool fallback) {
  id value = info[key];
  return [value isKindOfClass:NSNumber.class] ? [value boolValue] : fallback;
}

static double Number(NSDictionary* info, NSString* key) {
  id value = info[key];
  return [value isKindOfClass:NSNumber.class] ? [value doubleValue] : 0;
}

/// Starts handing every video window's state to `callback`, on the main thread as the engine posts it.
void oa_native_pip_observe(oa_native_pip_callback callback, void* context) {
  g_callback = callback;
  g_context = context;
  if (g_observer) {
    return;
  }
  g_windows = [NSHashTable weakObjectsHashTable];
  g_overlays = [NSMapTable weakToStrongObjectsMapTable];
  g_frame_observers = [NSMapTable weakToStrongObjectsMapTable];
  g_observer = [NSNotificationCenter.defaultCenter
      addObserverForName:kStateNotification
                  object:nil
                   queue:nil
              usingBlock:^(NSNotification* notification) {
                NSWindow* window = notification.object;
                if (![window isKindOfClass:NSWindow.class] || !g_callback) {
                  return;
                }
                [g_windows addObject:window];
                NSDictionary* info = notification.userInfo ?: @{};
                oa_native_pip_state state = {0};
                state.visible = Flag(info, @"visible", false);
                state.closed = Flag(info, @"closed", false);
                state.playing = Flag(info, @"playing", false);
                state.ended = Flag(info, @"ended", false);
                state.play_pause = Flag(info, @"playPause", false);
                state.playback_controls = Flag(info, @"playbackControls", true);
                state.live = Flag(info, @"live", false);
                state.muted = Flag(info, @"muted", false);
                state.mute_control = Flag(info, @"muteControl", false);
                state.previous_track = Flag(info, @"previousTrack", false);
                state.next_track = Flag(info, @"nextTrack", false);
                state.skip_ad = Flag(info, @"skipAd", false);
                state.microphone = Flag(info, @"microphone", false);
                state.microphone_muted = Flag(info, @"microphoneMuted", false);
                state.camera = Flag(info, @"camera", false);
                state.camera_on = Flag(info, @"cameraOn", false);
                state.hang_up = Flag(info, @"hangUp", false);
                state.title_required = Flag(info, @"titleRequired", false);
                state.prompt_shown = Flag(info, @"promptShown", false);
                state.position = Number(info, @"position");
                state.duration = Number(info, @"duration");
                state.rate = Number(info, @"rate");
                state.has_volume = [info[@"volume"] isKindOfClass:NSNumber.class] && Number(info, @"volume") >= 0;
                state.volume = MIN(Number(info, @"volume"), 1);
                NSDate* date = info[@"positionDate"];
                state.position_age = [date isKindOfClass:NSDate.class] ? MAX(-date.timeIntervalSinceNow, 0) : 0;
                NSValue* size = info[@"naturalSize"];
                if ([size isKindOfClass:NSValue.class]) {
                  state.natural_width = size.sizeValue.width;
                  state.natural_height = size.sizeValue.height;
                }
                NSString* title = info[@"sourceTitle"];
                state.source_title = [title isKindOfClass:NSString.class] ? title.UTF8String : "";
                g_callback(g_context, (uintptr_t)(__bridge void*)window, &state);
              }];
}

/// Sends `command` to the engine's video window, with `value` when `has_value`.
void oa_native_pip_send(uintptr_t address, const char* command, bool has_value, double value) {
  NSWindow* window = VideoWindow(address);
  if (!window || !command) {
    return;
  }
  NSMutableDictionary* info = [@{@"command" : @(command)} mutableCopy];
  if (has_value) {
    info[@"value"] = @(value);
  }
  [NSNotificationCenter.defaultCenter postNotificationName:kCommandNotification object:window userInfo:info];
}

static NSRect Flip(NSRect frame) {
  NSScreen* primary = NSScreen.screens.firstObject;
  if (!primary) {
    return frame;
  }
  return NSMakeRect(frame.origin.x, NSMaxY(primary.frame) - NSMaxY(frame), frame.size.width, frame.size.height);
}

static void Write(NSRect rect, double* out) {
  out[0] = rect.origin.x;
  out[1] = rect.origin.y;
  out[2] = rect.size.width;
  out[3] = rect.size.height;
}

/// The video window's frame and its screen's visible frame, as x, y, width and height in points from the primary
/// screen's top left, as GPUI counts. False once the window is gone.
bool oa_native_pip_frames(uintptr_t address, double* frame, double* visible) {
  NSWindow* window = VideoWindow(address);
  if (!window) {
    return false;
  }
  Write(Flip(window.frame), frame);
  NSScreen* screen = window.screen ?: NSScreen.mainScreen;
  Write(Flip(screen ? screen.visibleFrame : window.frame), visible);
  return true;
}

/// Moves and sizes the video window (GPUI's coordinates); the controls follow. `animate` takes AppKit's resize
/// motion.
void oa_native_pip_set_frame(uintptr_t address, double x, double y, double width, double height, bool animate) {
  NSWindow* window = VideoWindow(address);
  if (!window) {
    return;
  }
  const NSRect frame = Flip(NSMakeRect(x, y, width, height));
  if (NSEqualRects(frame, window.frame)) {
    return;
  }
  [window setFrame:frame display:YES animate:animate];
}

/// The pointer, in GPUI's coordinates.
void oa_native_pip_mouse_location(double* x, double* y) {
  NSScreen* primary = NSScreen.screens.firstObject;
  const NSPoint point = NSEvent.mouseLocation;
  *x = point.x;
  *y = primary ? NSMaxY(primary.frame) - point.y : point.y;
}

/// Hides the pointer until it moves, as a video playing under idle controls does.
void oa_native_pip_hide_cursor(void) {
  [NSCursor setHiddenUntilMouseMoves:YES];
}

/// Makes the window holding `view` clear and borderless, without the system's shadow (a titled window takes the
/// system's larger rounded corners): what it draws is all that shows. Picture in Picture's controls and Peek's card.
void oa_native_clear_window(void* view) {
  NSWindow* window = ((__bridge NSView*)view).window;
  window.styleMask = NSWindowStyleMaskBorderless | (window.styleMask & NSWindowStyleMaskNonactivatingPanel);
  window.opaque = NO;
  window.backgroundColor = NSColor.clearColor;
  window.hasShadow = NO;
}

/// Shows or hides the window holding `view` by its opacity: a window at none stays on screen, so the pages in it
/// keep drawing.
void oa_native_set_window_alpha(void* view, double alpha) {
  ((__bridge NSView*)view).window.alphaValue = alpha;
}

// Metal clears the page's entire slot, and a transparent panel has no window background.
// Put the fill under the document, inside the page's existing clip.
void oa_native_set_peek_page_background(void* view, float red, float green, float blue) {
  NSView* container = (__bridge NSView*)view;
  [CATransaction begin];
  [CATransaction setDisableActions:YES];
  container.wantsLayer = YES;
  container.layer.backgroundColor = [NSColor colorWithSRGBRed:red green:green blue:blue alpha:1].CGColor;
  [CATransaction commit];
}

/// The page container and the Metal view are siblings. A mask and a transform on their common layer keep
/// their edges together even if the engine, Metal and the window server deliver new frames at different times.
bool oa_native_prepare_peek(void* view) {
  NSView* overlay = (__bridge NSView*)view;
  NSView* host = overlay.superview;
  if (!host || host != overlay.window.contentView) {
    return false;
  }
  host.wantsLayer = YES;
  CALayer* layer = host.layer;
  return layer && !layer.mask && CATransform3DIsIdentity(layer.transform) && layer.opacity == 1;
}

static CGAffineTransform PeekTransform(NSView* host, const double* frame) {
  CALayer* layer = host.layer;
  const CGRect bounds = layer.bounds;
  const double scale = frame[4], dy = frame[5];
  const double cx = CGRectGetMinX(bounds) + frame[0] + frame[2] / 2;
  const double cy = host.isFlipped ? CGRectGetMinY(bounds) + frame[1] + frame[3] / 2
                                   : CGRectGetMaxY(bounds) - frame[1] - frame[3] / 2;
  const double ax = CGRectGetMinX(bounds) + layer.anchorPoint.x * CGRectGetWidth(bounds);
  const double ay = CGRectGetMinY(bounds) + layer.anchorPoint.y * CGRectGetHeight(bounds);
  return CGAffineTransformMake(scale, 0, 0, scale, (1 - scale) * (cx - ax),
                               (1 - scale) * (cy - ay) + (host.isFlipped ? dy : -dy));
}

// The moving clip cuts off the shadow drawn in Metal. Keep a stationary shadow below it in
// the popup until the clip comes off and the card's own shadow shows again.
static char kPeekShadow;

static void UpdatePeekShadow(CALayer* layer, BOOL flipped, const double* frame) {
  CALayer* shadow = objc_getAssociatedObject(layer, &kPeekShadow);
  [shadow removeAnimationForKey:@"peek.shadow"];
  BOOL visible = frame && frame[8] > 0 && frame[7] > 0 && layer.superlayer;
  if (shadow && (!visible || shadow.superlayer != layer.superlayer)) {
    [shadow removeFromSuperlayer];
    objc_setAssociatedObject(layer, &kPeekShadow, nil, OBJC_ASSOCIATION_RETAIN_NONATOMIC);
    shadow = nil;
  }
  if (!visible) return;
  if (!shadow) {
    // An earlier frame may have left the host in its strip. The caller sets the
    // new transform in this same transaction after the stationary path is placed.
    layer.affineTransform = CGAffineTransformIdentity;
    CGRect bounds = layer.bounds;
    CGRect card = CGRectMake(CGRectGetMinX(bounds) + frame[0],
                             flipped ? CGRectGetMinY(bounds) + frame[1] : CGRectGetMaxY(bounds) - frame[1] - frame[3],
                             frame[2], frame[3]);
    shadow = [CALayer layer];
    shadow.frame = [layer convertRect:card toLayer:layer.superlayer];
    // Closing scales both the corner and the opacity by the same reveal.
    CGFloat radius = frame[7] / frame[8];
    CGPathRef path = CGPathCreateWithRoundedRect(shadow.bounds, radius, radius, NULL);
    shadow.shadowPath = path;
    CGPathRelease(path);
    shadow.shadowColor = NSColor.blackColor.CGColor;
    shadow.shadowRadius = 24;
    shadow.shadowOffset = CGSizeMake(0, layer.superlayer.geometryFlipped ? 8 : -8);
    [layer.superlayer insertSublayer:shadow below:layer];
    objc_setAssociatedObject(layer, &kPeekShadow, shadow, OBJC_ASSOCIATION_RETAIN_NONATOMIC);
  }
  shadow.contentsScale = layer.contentsScale;
  shadow.shadowOpacity = (float)(0.3 * frame[8]);
}

/// The frame is in points down from the top of the window. A null frame restores the steady layout.
void oa_native_present_peek(void* view, const double* frame) {
  NSView* host = ((__bridge NSView*)view).superview;
  CALayer* layer = host.layer;
  if (!layer) {
    return;
  }
  [CATransaction begin];
  [CATransaction setDisableActions:YES];
  UpdatePeekShadow(layer, host.isFlipped, frame);
  [layer removeAnimationForKey:@"peek.open"];
  [layer.mask removeAnimationForKey:@"peek.height"];
  [layer.mask removeAnimationForKey:@"peek.radius"];
  if (frame) {
    const double x = frame[0], top = frame[1], width = frame[2], visible = frame[6], radius = frame[7];
    const CGRect bounds = layer.bounds;
    layer.affineTransform = PeekTransform(host, frame);
    layer.opacity = (float)frame[8];
    CALayer* mask = layer.mask ?: [CALayer layer];
    mask.anchorPoint = CGPointMake(0.5, host.isFlipped ? 0 : 1);
    mask.backgroundColor = NSColor.blackColor.CGColor;
    mask.cornerRadius = radius;
    mask.frame = CGRectMake(CGRectGetMinX(bounds) + x,
                            host.isFlipped ? CGRectGetMinY(bounds) + top : CGRectGetMaxY(bounds) - top - visible,
                            width, visible);
    layer.mask = mask;
  } else {
    layer.mask = nil;
    layer.affineTransform = CGAffineTransformIdentity;
    layer.opacity = 1;
  }
  [CATransaction commit];
}

static void AnimatePeek(CALayer* layer, NSString* key, NSString* path, NSArray* values, double duration) {
  CAKeyframeAnimation* animation = [CAKeyframeAnimation animationWithKeyPath:path];
  animation.values = values;
  animation.duration = duration;
  // Let the transaction start every layer together. A wall-clock start here spends
  // the first part of the spring drawing the panel while it is still invisible.
  [layer addAnimation:animation forKey:key];
}

// GPUI still sets the model opacity as it lays out the page. Let the compositor
// interpolate the visible opacity even when a renderer delays the next GPUI draw.
void* oa_native_peek_page_fade(void* view, const double* alpha, size_t count, double duration) {
  CALayer* layer = ((__bridge NSView*)view).layer;
  if (!layer || count < 2 || duration <= 0) return NULL;
  NSMutableArray* opacity = [NSMutableArray arrayWithCapacity:count];
  for (size_t i = 0; i < count; i++) [opacity addObject:@(alpha[i])];
  NSString* key = @"peek.page.opacity";
  AnimatePeek(layer, key, @"opacity", opacity, duration);
  __weak CALayer* page = layer;
  CAAnimation* opening = [layer animationForKey:key];
  void (^cancel)(void) = ^{
    CALayer* target = page;
    if ([target animationForKey:key] == opening) [target removeAnimationForKey:key];
  };
  return (__bridge_retained void*)[cancel copy];
}

void oa_native_end_peek_page_fade(void* handle) {
  void (^cancel)(void) = (__bridge_transfer void (^)(void))handle;
  cancel();
}

/// Keep the card and its clip moving between GPUI draws while the new page paints.
bool oa_native_open_peek(void* view, const double (*frames)[9], size_t count, double duration) {
  NSView* host = ((__bridge NSView*)view).superview;
  CALayer* layer = host.layer;
  if (!layer || count < 2 || duration <= 0) {
    return false;
  }
  NSMutableArray* transforms = [NSMutableArray arrayWithCapacity:count];
  NSMutableArray* heights = [NSMutableArray arrayWithCapacity:count];
  NSMutableArray* radii = [NSMutableArray arrayWithCapacity:count];
  for (size_t i = 0; i < count; i++) {
    [transforms addObject:[NSValue valueWithCATransform3D:CATransform3DMakeAffineTransform(PeekTransform(host, frames[i]))]];
    [heights addObject:@(frames[i][6])];
    [radii addObject:@(frames[i][7])];
  }
  [CATransaction begin];
  oa_native_present_peek(view, frames[count - 1]);
  AnimatePeek(layer, @"peek.open", @"transform", transforms, duration);
  AnimatePeek(layer.mask, @"peek.height", @"bounds.size.height", heights, duration);
  AnimatePeek(layer.mask, @"peek.radius", @"cornerRadius", radii, duration);
  CALayer* shadow = objc_getAssociatedObject(layer, &kPeekShadow);
  if (shadow && frames[count - 1][7] > 0) {
    // The corner radius already tracks the clamped opening progress.
    NSMutableArray* opacities = [NSMutableArray arrayWithCapacity:count];
    for (size_t i = 0; i < count; i++) {
      [opacities addObject:@(0.3 * frames[i][7] / frames[count - 1][7])];
    }
    AnimatePeek(shadow, @"peek.shadow", @"shadowOpacity", opacities, duration);
  }
  [CATransaction commit];
  return true;
}

/// Makes the window holding `view` the key window; a panel that does not activate leaves the app where it is.
void oa_native_make_key_window(void* view) {
  [((__bridge NSView*)view).window makeKeyWindow];
}

/// Puts the window holding `overlay` over the video window: clear, never key, at the video's level and frame,
/// moving and resizing with it. The video takes the controls' rounded corners.
void oa_native_pip_attach(uintptr_t address, void* overlay) {
  NSWindow* window = VideoWindow(address);
  NSWindow* panel = ((__bridge NSView*)overlay).window;
  if (!window || !panel) {
    return;
  }
  oa_native_clear_window(overlay);
  panel.hidesOnDeactivate = NO;
  panel.acceptsMouseMovedEvents = YES;
  panel.collectionBehavior = NSWindowCollectionBehaviorCanJoinAllSpaces |
                             NSWindowCollectionBehaviorFullScreenAuxiliary | NSWindowCollectionBehaviorIgnoresCycle;
  if ([panel isKindOfClass:NSPanel.class]) {
    ((NSPanel*)panel).becomesKeyOnlyIfNeeded = YES;
  }
  // The controls' window clips to the same corners and draws the border over everything in it, the dim included.
  NSView* view = (__bridge NSView*)overlay;
  view.wantsLayer = YES;
  view.layer.cornerRadius = kCornerRadius;
  view.layer.cornerCurve = kCACornerCurveContinuous;
  view.layer.masksToBounds = YES;
  view.layer.borderWidth = 1;
  view.layer.borderColor = [NSColor.whiteColor colorWithAlphaComponent:0.12].CGColor;
  CALayer* layer = window.contentView.layer;
  if (layer) {
    layer.cornerRadius = kCornerRadius;
    layer.cornerCurve = kCACornerCurveContinuous;
    layer.masksToBounds = YES;
    [window invalidateShadow];
  }
  panel.level = window.level;
  [panel setFrame:window.frame display:NO];
  if (panel.parentWindow != window) {
    [panel.parentWindow removeChildWindow:panel];
    [window addChildWindow:panel ordered:NSWindowAbove];
  }
  [panel orderFront:nil];
  [g_overlays setObject:panel forKey:window];
  if (![g_frame_observers objectForKey:window]) {
    __weak NSWindow* weakWindow = window;
    void (^follow)(NSNotification*) = ^(__unused NSNotification* notification) {
      NSWindow* video = weakWindow;
      NSWindow* controls = video ? [g_overlays objectForKey:video] : nil;
      if (controls && controls.parentWindow == video && !NSEqualRects(controls.frame, video.frame)) {
        [controls setFrame:video.frame display:YES];
      }
    };
    NSNotificationCenter* center = NSNotificationCenter.defaultCenter;
    [g_frame_observers
        setObject:@[
          [center addObserverForName:NSWindowDidResizeNotification object:window queue:nil usingBlock:follow],
          [center addObserverForName:NSWindowDidMoveNotification object:window queue:nil usingBlock:follow],
        ]
           forKey:window];
  }
}

/// Takes the controls off the video window and hides them; `forget` retires this panel and its observers.
void oa_native_pip_detach(uintptr_t address, void* overlay, bool forget) {
  NSWindow* panel = ((__bridge NSView*)overlay).window;
  if (panel) {
    [panel.parentWindow removeChildWindow:panel];
    [panel orderOut:nil];
  }
  NSWindow* window = VideoWindow(address);
  if (!window || !forget) {
    return;
  }
  for (id observer in [g_frame_observers objectForKey:window]) {
    [NSNotificationCenter.defaultCenter removeObserver:observer];
  }
  [g_frame_observers removeObjectForKey:window];
  [g_overlays removeObjectForKey:window];
  // The next show may already be queued behind this hide. The weak table tracks the video's own lifetime.
}
