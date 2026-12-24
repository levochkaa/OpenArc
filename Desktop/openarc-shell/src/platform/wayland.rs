//! A page is a texture inside the shell's Wayland surface. The engines have
//! separate display connections, so a wl_surface cannot serve as a foreign
//! child window handle. Keep one readback in flight per visible page.
use super::*;
use gpui::{
    Bounds, Corners, ImageFrame, InteractiveElement as _, Keystroke, Modifiers, MouseButton, ParentElement as _,
    Pixels, Point, RenderImage, StatefulInteractiveElement as _, div, px,
};
use openarc_chrome::embed::{PageFrame, PageInput};
use std::{
    cell::{Cell, RefCell},
    sync::Arc,
    task::{Poll, Waker},
    time::Duration,
};

#[derive(Default)]
pub(super) struct Frames {
    image: RefCell<Option<Arc<RenderImage>>>,
    pending: Cell<bool>,
    idle: Cell<u8>,
    waiting: Cell<Option<Waker>>,
    painted: RefCell<std::rc::Weak<()>>,
    scale: Cell<f32>,
    pressed: Cell<Option<MouseButton>>,
    generation: Cell<u64>,
    focused: Cell<Option<bool>>,
    marked: Cell<usize>,
    /// The engine's serial for `image`, 0 when only a read can tell whether the page changed.
    seen: Cell<u64>,
    /// The page's left edge moved last and its right one stands still, where a picture of the size before belongs.
    stands_right: Cell<bool>,
    stall_subscription: RefCell<Option<gpui::Subscription>>,
    stalled: Cell<bool>,
    before_paint: Cell<bool>,
    stall_target: RefCell<Option<(u64, PageId, std::rc::Weak<dyn PageEngine>)>>,
}

/// Where a picture of the page goes in the page's `bounds`: all of it, or, taken before the page changed its size, at
/// its own size and at the edge that stands still, since stretching it would move everything in it.
fn picture_bounds(
    bounds: Bounds<Pixels>,
    picture: gpui::Size<gpui::DevicePixels>,
    scale: f32,
    stands_right: bool,
) -> Bounds<Pixels> {
    let size = picture.map(|length| px(length.0 as f32 / scale));
    let apart = |length: Pixels, picture: Pixels| f32::from(length - picture).abs() * scale > 1.5;
    if !apart(bounds.size.width, size.width) && !apart(bounds.size.height, size.height) {
        return bounds;
    }
    let left = if stands_right { bounds.right() - size.width } else { bounds.left() };
    Bounds::new(gpui::point(left, bounds.top()), size)
}

#[test]
fn an_older_picture_keeps_its_size_at_the_still_edge() {
    use gpui::{DevicePixels, point, size};
    let page = Bounds::new(point(px(10.), px(50.)), size(px(1000.), px(600.)));
    let picture = |width, height| size(DevicePixels(width), DevicePixels(height));
    // Its own size, to a device pixel.
    assert_eq!(picture_bounds(page, picture(2000, 1201), 2., true), page);
    // The sidebar beside it opens or closes: the right edge stands still. The chat's side: the left one does.
    let narrow = size(px(800.), px(600.));
    assert_eq!(picture_bounds(page, picture(1600, 1200), 2., true), Bounds::new(point(px(210.), px(50.)), narrow));
    assert_eq!(picture_bounds(page, picture(1600, 1200), 2., false), Bounds::new(page.origin, narrow));
}

/// Keep reading quickly for the first few unchanged frames after input.
const FAST_READS: u8 = 8;

impl Frames {
    /// Watch the destination even when a tab is selected before its next paint.
    /// Only a weak reference crosses the window-to-page boundary.
    pub(super) fn observe_window(self: &Rc<Self>, window: &Window) {
        let weak = Rc::downgrade(self);
        if let Some((initial, subscription)) = window.observe_compositor_stall(move |stalled| {
            if let Some(state) = weak.upgrade() {
                state.stall_changed(stalled);
            }
        }) {
            self.stall_subscription.replace(Some(subscription));
            self.stalled.set(initial);
        }
    }

    fn stall_changed(&self, stalled: bool) {
        self.stalled.set(stalled);
        self.forward_stall();
        if !stalled {
            // The page repaints now. Leave the idle pace, or its old picture stays up for another 110 ms.
            self.wake();
        }
    }

    pub(super) fn shown(&self, page: PageId, engine: &Rc<dyn PageEngine>) {
        self.before_paint.set(true);
        self.stall_target.replace(Some((self.generation.get(), page, Rc::downgrade(engine))));
        if self.stalled.get() {
            self.forward_stall();
        }
    }

    fn can_forward(&self, generation: u64) -> bool {
        self.generation.get() == generation && (self.before_paint.get() || self.can_poll(generation))
    }

    fn forward_stall(&self) {
        let target = self.stall_target.borrow().clone();
        if let Some((generation, page, engine)) = target
            && self.can_forward(generation)
            && let Some(engine) = engine.upgrade()
        {
            engine.set_occluded(page, self.stalled.get());
        }
    }

    pub(super) fn hide(&self) {
        self.generation.set(self.generation.get().wrapping_add(1));
        self.stall_target.take();
        self.before_paint.set(false);
        self.pressed.take();
        self.marked.set(0);
        self.image.take();
        self.painted.take();
        self.focused.take();
        self.seen.set(0);
        self.pending.set(false);
        self.wake();
    }

    fn wake(&self) {
        self.idle.set(0);
        if let Some(waiter) = self.waiting.take() {
            waiter.wake();
        }
    }

    // Pointer, keyboard and IME input must not sit behind the idle polling interval.
    async fn wait_for_input(&self, generation: u64, timer: impl Future<Output = ()>) {
        let mut timer = std::pin::pin!(timer);
        std::future::poll_fn(|cx| {
            if self.generation.get() != generation {
                // A later generation may already have registered its own waker.
                return Poll::Ready(());
            }
            if self.idle.get() == 0 || timer.as_mut().poll(cx).is_ready() {
                self.waiting.take();
                return Poll::Ready(());
            }
            self.waiting.set(Some(cx.waker().clone()));
            Poll::Pending
        })
        .await
    }

    // The element tree owns the token, never a readback or its timer. A page can
    // stay alive after leaving the tree, for example in a closed chat panel.
    fn painted(&self, window: &mut Window) {
        let token = window.with_global_id("page-frame".into(), |id, window| {
            window.with_element_state(id, |token: Option<Rc<()>>, _| {
                let token = token.unwrap_or_default();
                (Rc::downgrade(&token), token)
            })
        });
        self.painted.replace(token);
    }

    fn can_poll(&self, generation: u64) -> bool {
        self.generation.get() == generation && self.painted.borrow().strong_count() != 0
    }

    pub(super) fn apply_scale(&self, page: PageId, engine: &dyn PageEngine) {
        if self.scale.get() > 0. {
            engine.set_device_scale(page, self.scale.get());
        }
    }

    // A real request consumes the previous confirmation. A failed, malformed or
    // superseded reply must never let the next poll reuse an unconfirmed image.
    fn reuse_image(&self, serial: u64) -> bool {
        if self.idle.get() > FAST_READS && serial != 0 && self.seen.get() == serial && self.image.borrow().is_some() {
            return true;
        }
        self.seen.set(0);
        false
    }

    // WebKitGTK and Ladybird hand over each repaint once. Keep it even if the page has
    // left the element tree since the request. Only hide() makes the reply obsolete.
    fn changed_frame(
        &self,
        generation: u64,
        serial: u64,
        PageFrame { width, height, bgra }: PageFrame<'_>,
    ) -> Option<ImageFrame> {
        if self.generation.get() != generation {
            return None;
        }
        if self.image.borrow().as_ref().is_some_and(|image| {
            let size = image.size(0);
            size.width.0 == width as i32 && size.height.0 == height as i32 && image.as_bytes(0) == Some(bgra.as_ref())
        }) {
            // Only confirm pixels already displayed. Changed pixels are delivered
            // asynchronously and go through the fast polling path again.
            self.seen.set(serial);
            return None;
        }
        ImageFrame::from_bgra(width, height, bgra.into_owned(), Duration::ZERO).ok()
    }

    fn request(self: &Rc<Self>, page: PageId, engine: &Rc<dyn PageEngine>, window: &Window, cx: &App) {
        if self.pending.replace(true) {
            return;
        }
        let generation = self.generation.get();
        // Arm damage tracking before the last fast read, so a change during that
        // read invalidates its serial. Engines without damage tracking return zero.
        let serial = if self.idle.get() >= FAST_READS { engine.frame_serial(page) } else { 0 };
        let skipped = self.reuse_image(serial);
        let receiver = if skipped {
            None
        } else {
            let weak = Rc::downgrade(self);
            let (tx, rx) = async_channel::bounded(1);
            // Compare while the engine owns the buffer. Only a changed image
            // needs to cross the asynchronous hand-off to the window.
            engine.request_frame(
                page,
                Box::new(move |frame| {
                    let changed = frame.and_then(|frame| weak.upgrade()?.changed_frame(generation, serial, frame));
                    let _ = tx.try_send(changed);
                }),
            );
            Some(rx)
        };
        let weak = Rc::downgrade(self);
        let engine = Rc::downgrade(engine);
        window
            .spawn(cx, async move |cx| {
                let changed = match receiver {
                    Some(rx) => rx.recv().await.ok().flatten(),
                    None => None,
                };
                let Some(state) = weak.upgrade() else {
                    return;
                };
                if state.generation.get() != generation {
                    return;
                }
                if let Some(frame) = changed {
                    state.idle.set(0);
                    let image = Arc::new(RenderImage::from_frames([frame]));
                    state.pending.set(false);
                    let _ = cx.update(|window, _| {
                        if let Some(old) = state.image.replace(Some(image)) {
                            let _ = window.drop_image(old);
                        }
                        // WebKitGTK consumes its dirty flag on read. If this page left the
                        // tree before delivery, keep the new pixels for its next paint.
                        if state.can_poll(generation) {
                            window.refresh();
                        }
                    });
                } else if !state.can_poll(generation) {
                    state.pending.set(false);
                } else {
                    let idle = state.idle.get().saturating_add(1);
                    state.idle.set(idle);
                    // Idle documents don't need a full-size readback on every refresh.
                    if idle > FAST_READS {
                        // Check again sooner when a round trip to the compositor was avoided.
                        let wait = Duration::from_millis(if skipped { 110 } else { 120 });
                        state.wait_for_input(generation, cx.background_executor().timer(wait)).await;
                    } else {
                        cx.background_executor().timer(Duration::from_millis(16)).await;
                    }
                    if state.generation.get() != generation {
                        return;
                    }
                    state.pending.set(false);
                    let _ = cx.update(|window, _| {
                        if !state.can_poll(generation) || !window.is_visible() {
                            return;
                        }
                        let read = move |window: &mut Window, cx: &mut App| {
                            if let Some(state) = weak.upgrade()
                                && state.can_poll(generation)
                                && window.is_visible()
                                && let Some(engine) = engine.upgrade()
                            {
                                state.request(page, &engine, window, cx);
                            }
                        };
                        if state.idle.get() > FAST_READS {
                            window.on_next_compositor_frame(read);
                        } else {
                            // Do not wait for another vblank after user input.
                            window.on_next_frame(read);
                        }
                    });
                }
            })
            .detach();
    }
}

fn modifiers(m: Modifiers) -> i32 {
    i32::from(m.shift) | i32::from(m.control) << 1 | i32::from(m.alt) << 2 | i32::from(m.platform) << 3
}

fn paste_key(k: &Keystroke) -> bool {
    let m = k.modifiers;
    !m.alt && !m.platform && ((m.control && k.key == "v") || (!m.control && m.shift && k.key == "insert"))
}

/// Only read the system clipboard in response to a paste action.
pub(crate) fn import_clipboard(engine: &dyn PageEngine, page: PageId, cx: &mut App) {
    if engine.page_engine_name(page) != "ladybird" {
        let text = cx.read_from_clipboard().and_then(|item| item.text()).unwrap_or_default();
        engine.page_input(page, &PageInput { kind: 8, text, ..Default::default() });
    }
}

fn key_code(key: &str) -> i32 {
    match key {
        "backspace" => 8,
        "tab" => 9,
        "enter" | "return" => 13,
        "shift" => 16,
        "control" => 17,
        "alt" => 18,
        "escape" => 27,
        "space" => 32,
        "pageup" => 33,
        "pagedown" => 34,
        "end" => 35,
        "home" => 36,
        "left" => 37,
        "up" => 38,
        "right" => 39,
        "down" => 40,
        "insert" => 45,
        "delete" => 46,
        ";" => 186,
        "=" => 187,
        "," => 188,
        "-" => 189,
        "." => 190,
        "/" => 191,
        "`" => 192,
        "[" => 219,
        "\\" => 220,
        "]" => 221,
        "'" => 222,
        k if k.len() == 1 && k.as_bytes()[0].is_ascii_alphanumeric() => i32::from(k.as_bytes()[0].to_ascii_uppercase()),
        k => k
            .strip_prefix('f')
            .and_then(|n| n.parse::<i32>().ok())
            .filter(|n| (1..=24).contains(n))
            .map_or(0, |n| 111 + n),
    }
}

#[derive(Clone)]
struct Target {
    page: PageId,
    engine: Rc<dyn PageEngine>,
    frames: Rc<Frames>,
    bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
}

impl Target {
    fn pointer(
        &self,
        mut input: PageInput,
        p: Point<Pixels>,
        button: Option<MouseButton>,
        m: Modifiers,
        window: &Window,
    ) {
        let Some(bounds) = self.bounds.get() else {
            return;
        };
        let local = p - bounds.origin;
        input.x = f32::from(local.x) * window.scale_factor();
        input.y = f32::from(local.y) * window.scale_factor();
        input.modifiers = modifiers(m);
        input.button = match button {
            Some(MouseButton::Left) => 1,
            Some(MouseButton::Middle) => 2,
            Some(MouseButton::Right) => 3,
            _ => 0,
        };
        self.frames.wake();
        self.engine.page_input(self.page, &input);
    }

    fn key(&self, kind: i32, k: &Keystroke) {
        let code = key_code(&k.key);
        let text = if k.modifiers.control || k.modifiers.platform {
            String::new()
        } else {
            k.key_char.clone().unwrap_or_else(|| match code {
                32 => " ".into(),
                13 => "\r".into(),
                _ => String::new(),
            })
        };
        self.frames.wake();
        self.engine.page_input(
            self.page,
            &PageInput { kind, modifiers: modifiers(k.modifiers), key_code: code, text, ..Default::default() },
        );
    }
}

impl PageSurface {
    pub(super) fn wayland_element(&self) -> AnyElement {
        let Some((page, engine)) = self.page.borrow().clone() else {
            return div().size_full().into_any_element();
        };
        let target = Target { page, engine, frames: self.frames.clone(), bounds: self.laid_out.clone() };
        let placed = self.placed.clone();
        let corners = self.corners.clone();
        let paint = target.clone();
        let generation = paint.frames.generation.get();
        let focus_for_input = self.focus_handle.clone();
        let pass = self.passing_input.get();
        let canvas = gpui::canvas(
            |_, _, _| {},
            move |bounds, _, window, cx| {
                if paint.frames.generation.get() != generation {
                    return;
                }
                let scale = window.scale_factor();
                paint.bounds.set(Some(bounds));
                let focused = !pass && window.is_window_active() && focus_for_input.is_focused(window);
                if paint.frames.focused.replace(Some(focused)) != Some(focused) {
                    paint.frames.wake();
                    paint.engine.set_focus(page, focused);
                    if !focused {
                        paint.frames.marked.set(0);
                    }
                }
                if focused {
                    window.handle_input(&focus_for_input, paint.clone(), cx);
                }
                let pxs = |v: Pixels| (f32::from(v) * scale).round() as i32;
                let device =
                    (pxs(bounds.origin.x), pxs(bounds.origin.y), pxs(bounds.size.width), pxs(bounds.size.height));
                if device.2 <= 0 || device.3 <= 0 {
                    return;
                }
                if paint.frames.scale.replace(scale) != scale {
                    paint.engine.set_device_scale(page, scale);
                }
                let before = placed.replace(Some(device));
                if before.map(|v| (v.2, v.3)) != Some((device.2, device.3)) {
                    // Only the left edge moved: an older picture of the page stands at the right one.
                    paint
                        .frames
                        .stands_right
                        .set(before.is_some_and(|v| v.0 != device.0 && (v.0 + v.2 - device.0 - device.2).abs() <= 1));
                    paint.frames.wake();
                    paint.engine.set_bounds(page, (0, 0, device.2, device.3));
                }
                if let Some(image) = paint.frames.image.borrow().as_ref() {
                    let (radius, mask) = corners.get();
                    let r = |bit| if mask & bit != 0 { radius } else { px(0.) };
                    let round = Corners { top_left: r(1), top_right: r(2), bottom_left: r(4), bottom_right: r(8) };
                    let drawn = picture_bounds(bounds, image.size(0), scale, paint.frames.stands_right.get());
                    let _ = window.paint_image(bounds, drawn, round, image.clone(), 0, false);
                }
                let frames = &paint.frames;
                if frames.generation.get() != generation {
                    return;
                }
                let sync = frames.before_paint.replace(false) || !frames.can_poll(generation);
                frames.painted(window);
                if sync {
                    frames.stall_target.replace(Some((generation, page, Rc::downgrade(&paint.engine))));
                    frames.forward_stall();
                }
                if window.is_visible() && frames.can_poll(generation) {
                    paint.frames.request(page, &paint.engine, window, cx);
                }
            },
        )
        .size_full();
        let focus = self.focus_handle.clone();
        let mut surface = div().id(("wayland-page", page)).track_focus(&focus).size_full().child(canvas);
        if self.passing_input.get() {
            return surface
                .on_mouse_down(MouseButton::Left, move |_, window, cx| window.focus(&focus, cx))
                .into_any_element();
        }
        for button in [MouseButton::Left, MouseButton::Middle, MouseButton::Right] {
            let down = target.clone();
            let up = target.clone();
            let outside = target.clone();
            let focus = focus.clone();
            surface = surface
                .on_mouse_down(button, move |ev, window, cx| {
                    window.focus(&focus, cx);
                    down.engine.set_focus(page, true);
                    down.frames.focused.set(Some(true));
                    down.frames.pressed.set(Some(button));
                    down.pointer(
                        PageInput { kind: 1, clicks: ev.click_count as i32, ..Default::default() },
                        ev.position,
                        Some(button),
                        ev.modifiers,
                        window,
                    );
                })
                .on_mouse_up(button, move |ev, window, _| {
                    if up.frames.pressed.take() == Some(button) {
                        up.pointer(
                            PageInput { kind: 2, clicks: ev.click_count as i32, ..Default::default() },
                            ev.position,
                            Some(button),
                            ev.modifiers,
                            window,
                        );
                    }
                })
                .on_mouse_up_out(button, move |ev, window, _| {
                    if outside.frames.pressed.take() == Some(button) {
                        outside.pointer(
                            PageInput { kind: 2, ..Default::default() },
                            ev.position,
                            Some(button),
                            ev.modifiers,
                            window,
                        );
                    }
                });
        }
        for (direction, forward) in
            [(gpui::NavigationDirection::Back, false), (gpui::NavigationDirection::Forward, true)]
        {
            let nav = target.clone();
            surface = surface.on_mouse_up(MouseButton::Navigate(direction), move |_, _, cx| {
                use crate::engine::PageCommand;
                nav.frames.wake();
                nav.engine.command(page, if forward { PageCommand::Forward } else { PageCommand::Back });
                cx.stop_propagation();
            });
        }
        let movement = target.clone();
        let wheel = target.clone();
        let leave = target.clone();
        let down = target.clone();
        surface
            .on_mouse_move(move |ev, window, _| {
                movement.pointer(PageInput::default(), ev.position, ev.pressed_button, ev.modifiers, window);
            })
            .on_hover(move |hover, window, _| {
                if !*hover {
                    leave.pointer(
                        PageInput { kind: 3, ..Default::default() },
                        window.mouse_position(),
                        None,
                        Modifiers::default(),
                        window,
                    );
                }
            })
            .on_scroll(move |ev, window, cx| {
                let delta = ev.delta.pixel_delta(px(40.));
                let scale = window.scale_factor();
                wheel.pointer(
                    PageInput {
                        kind: 4,
                        dx: f32::from(delta.x) * scale,
                        dy: f32::from(delta.y) * scale,
                        ..Default::default()
                    },
                    ev.position,
                    None,
                    ev.modifiers,
                    window,
                );
                cx.stop_propagation();
            })
            .on_key_down(move |ev, _, cx| {
                let k = &ev.keystroke;
                if paste_key(k) {
                    if down.engine.page_engine_name(page) == "ladybird" {
                        // Ladybird reads the system clipboard through its existing host IPC.
                        let command = if k.modifiers.shift && k.key == "v" { "paste_plain" } else { "paste" };
                        down.frames.wake();
                        down.engine.context_command(page, command, "", (0, 0));
                        cx.stop_propagation();
                        return;
                    }
                    import_clipboard(&*down.engine, page, cx);
                }
                down.key(5, k);
                // The Wayland backend inserts printable keys again through InputHandler
                // unless the key was consumed. Keep shortcut resolution in GPUI.
                if k.key_char.is_some() && !k.modifiers.control && !k.modifiers.alt && !k.modifiers.platform {
                    cx.stop_propagation();
                }
            })
            .on_key_up(move |ev, _, _| target.key(6, &ev.keystroke))
            .into_any_element()
    }
}

#[test]
fn page_keys_use_chromium_codes() {
    assert_eq!(key_code("a"), 65);
    assert_eq!(key_code("f12"), 123);
    assert_eq!(key_code("left"), 37);
    assert_eq!(key_code("enter"), 13);
    assert_eq!(key_code("ж"), 0);
}

// wl_output rounds the buffer scale up. xdg-output gives the logical size,
// rounded to a whole pixel. Recover the fractional-scale-v1 steps from the
// longer edge and check both edges before trusting the result.
fn screen_scale((width, height): (i32, i32), logical: Option<(i32, i32)>, buffer_scale: i32) -> f64 {
    if let Some((w, h)) = logical
        && w > 0
        && h > 0
    {
        let ratio = f64::from(width.max(height)) / f64::from(w.max(h));
        let scale = (ratio * 120.0).round() / 120.0;
        if (0.5..=8.0).contains(&scale)
            && (f64::from(width) / scale - f64::from(w)).abs() <= 1.0
            && (f64::from(height) / scale - f64::from(h)).abs() <= 1.0
        {
            return scale;
        }
    }
    f64::from(buffer_scale.max(1))
}

#[test]
fn screen_scale_preserves_fractional_and_integer_logical_bounds() {
    assert_eq!(screen_scale((1710, 1000), Some((1368, 800)), 2), 1.25);
    assert_eq!(screen_scale((1200, 2052), Some((800, 1368)), 2), 1.5);
    assert_eq!(screen_scale((2560, 1440), Some((1463, 823)), 2), 1.75);
    assert_eq!(screen_scale((2732, 1600), Some((1366, 800)), 2), 2.0);
    assert_eq!(screen_scale((1920, 1080), None, 2), 2.0);
    assert_eq!(screen_scale((1920, 1080), Some((0, 0)), 0), 1.0);
    assert_eq!(screen_scale((1920, 1080), Some((1280, 1080)), 2), 2.0);
}

/// Ozone needs the initial screen geometry before the GPUI window exists.
/// Observe the current mode of the first output over a short-lived connection.
pub(crate) fn screen_size() -> Option<(i32, i32, f64)> {
    use wayland_client::{
        Connection, Dispatch, QueueHandle, WEnum,
        globals::{GlobalListContents, registry_queue_init},
        protocol::{wl_output, wl_registry},
    };
    use wayland_protocols::xdg::xdg_output::zv1::client::{
        zxdg_output_manager_v1::ZxdgOutputManagerV1, zxdg_output_v1,
    };
    #[derive(Default)]
    struct Screen {
        logical: Option<(i32, i32)>,
        mode: Option<(i32, i32)>,
        rotated: bool,
        scale: i32,
    }
    impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for Screen {
        fn event(
            _: &mut Self,
            _: &wl_registry::WlRegistry,
            _: wl_registry::Event,
            _: &GlobalListContents,
            _: &Connection,
            _: &QueueHandle<Self>,
        ) {
        }
    }
    impl Dispatch<wl_output::WlOutput, ()> for Screen {
        fn event(
            s: &mut Self,
            _: &wl_output::WlOutput,
            event: wl_output::Event,
            _: &(),
            _: &Connection,
            _: &QueueHandle<Self>,
        ) {
            match event {
                wl_output::Event::Scale { factor } => s.scale = factor,
                wl_output::Event::Mode { flags: WEnum::Value(flags), width, height, .. }
                    if flags.contains(wl_output::Mode::Current) && width > 0 && height > 0 =>
                {
                    s.mode = Some((width, height))
                }
                wl_output::Event::Geometry { transform: WEnum::Value(transform), .. } => {
                    s.rotated = matches!(
                        transform,
                        wl_output::Transform::_90
                            | wl_output::Transform::_270
                            | wl_output::Transform::Flipped90
                            | wl_output::Transform::Flipped270
                    )
                }
                _ => {}
            }
        }
    }
    wayland_client::delegate_noop!(Screen: ZxdgOutputManagerV1);
    impl Dispatch<zxdg_output_v1::ZxdgOutputV1, ()> for Screen {
        fn event(
            screen: &mut Self,
            _: &zxdg_output_v1::ZxdgOutputV1,
            event: zxdg_output_v1::Event,
            _: &(),
            _: &Connection,
            _: &QueueHandle<Self>,
        ) {
            if let zxdg_output_v1::Event::LogicalSize { width, height } = event {
                screen.logical = Some((width, height));
            }
        }
    }
    // An inherited socket belongs to the application connection.
    if std::env::var_os("WAYLAND_SOCKET").is_some() {
        return None;
    }
    let conn = Connection::connect_to_env().ok()?;
    let (globals, mut queue) = registry_queue_init::<Screen>(&conn).ok()?;
    let handle = queue.handle();
    let output: wl_output::WlOutput = globals.bind(&handle, 1..=2, ()).ok()?;
    if let Ok(manager) = globals.bind::<ZxdgOutputManagerV1, _, _>(&handle, 1..=3, ()) {
        manager.get_xdg_output(&output, &handle, ());
    }
    let mut screen = Screen::default();
    queue.roundtrip(&mut screen).ok()?;
    let (w, h) = screen.mode?;
    let (w, h) = if screen.rotated { (h, w) } else { (w, h) };
    Some((w, h, screen_scale((w, h), screen.logical, screen.scale)))
}

thread_local! {
    static CLIPBOARD: RefCell<Option<async_channel::Sender<String>>> = const {RefCell::new(None)};
}

/// GTK and Chromium operate on the UI thread, sometimes during a page callback.
/// Publish their writes on the next turn rather than re-entering the GPUI app.
pub(crate) fn copied(text: &str) {
    CLIPBOARD.with_borrow(|tx| {
        if let Some(tx) = tx {
            let _ = tx.force_send(text.into());
        }
    });
}

pub(crate) fn install_clipboard(cx: &mut App) {
    let (tx, rx) = async_channel::bounded(1);
    CLIPBOARD.set(Some(tx));
    openarc_chrome::embed::set_clipboard_sink(copied);
    cx.spawn(async move |cx| {
        while let Ok(text) = rx.recv().await {
            cx.update(|cx| cx.write_to_clipboard(gpui::ClipboardItem::new_string(text)));
        }
    })
    .detach();
}

use std::ops::Range;

// Web content owns the field and its selection. Don't expose document text
// (especially password fields) to the compositor. Only forward committed text.
impl gpui::InputHandler for Target {
    fn selected_text_range(&mut self, _: bool, _: &mut Window, _: &mut App) -> Option<gpui::UTF16Selection> {
        Some(gpui::UTF16Selection { range: 0..0, reversed: false })
    }

    fn marked_text_range(&mut self, _: &mut Window, _: &mut App) -> Option<Range<usize>> {
        let count = self.frames.marked.get();
        (count != 0).then_some(0..count)
    }

    fn text_for_range(
        &mut self,
        _: Range<usize>,
        _: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut App,
    ) -> Option<String> {
        None
    }

    fn replace_text_in_range(&mut self, _: Option<Range<usize>>, text: &str, _: &mut Window, _: &mut App) {
        self.frames.marked.set(0);
        if !text.is_empty() {
            self.frames.wake();
            self.engine.page_input(self.page, &PageInput { kind: 7, text: text.into(), ..Default::default() });
        }
    }
    fn replace_and_mark_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        text: &str,
        _: Option<Range<usize>>,
        _: &mut Window,
        _: &mut App,
    ) {
        self.frames.marked.set(text.encode_utf16().count());
    }
    fn unmark_text(&mut self, _: &mut Window, _: &mut App) {
        self.frames.marked.set(0);
    }
    fn bounds_for_range(&mut self, _: Range<usize>, window: &mut Window, _: &mut App) -> Option<Bounds<Pixels>> {
        let bounds = self.bounds.get()?;
        let point = window.mouse_position();
        let origin = if bounds.contains(&point) { point } else { bounds.origin };
        Some(Bounds::new(origin, gpui::size(px(1.), px(18.))))
    }
    fn character_index_for_point(&mut self, _: Point<Pixels>, _: &mut Window, _: &mut App) -> Option<usize> {
        None
    }
}

#[test]
fn hiding_a_page_discards_its_texture_and_invalidates_outstanding_reads() {
    let state = Frames::default();
    let frame = ImageFrame::from_bgra(1, 1, vec![0; 4], Duration::ZERO).unwrap();
    state.image.replace(Some(Arc::new(RenderImage::from_frames([frame]))));
    state.pending.set(true);
    state.pressed.set(Some(MouseButton::Left));
    let ticket = state.generation.get();
    state.hide();
    assert_ne!(ticket, state.generation.get());
    assert!(state.image.borrow().is_none());
    assert!(!state.pending.get());
    assert_eq!(state.pressed.get(), None);
}

#[test]
fn idle_wait_ends_on_input_and_a_retired_wait_cannot_catch_a_new_wakeup() {
    use std::future::pending;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::task::{Context, Wake};

    #[derive(Default)]
    struct Signals(AtomicUsize);
    impl Wake for Signals {
        fn wake(self: Arc<Self>) {
            self.0.fetch_add(1, Ordering::Relaxed);
        }
    }

    let state = Frames::default();
    let signals = Arc::new(Signals::default());
    let waker = Waker::from(signals.clone());
    let mut cx = Context::from_waker(&waker);
    state.idle.set(9);
    let mut wait = std::pin::pin!(state.wait_for_input(state.generation.get(), pending()));
    assert!(wait.as_mut().poll(&mut cx).is_pending());
    state.wake();
    assert_eq!(signals.0.load(Ordering::Relaxed), 1);
    assert!(wait.as_mut().poll(&mut cx).is_ready());

    state.idle.set(9);
    let mut old = std::pin::pin!(state.wait_for_input(state.generation.get(), pending()));
    assert!(old.as_mut().poll(&mut cx).is_pending());
    state.hide();
    state.idle.set(9);
    let mut current = std::pin::pin!(state.wait_for_input(state.generation.get(), pending()));
    assert!(current.as_mut().poll(&mut cx).is_pending());
    assert!(old.as_mut().poll(&mut cx).is_ready());
    assert_eq!(signals.0.load(Ordering::Relaxed), 2);
    state.wake();
    assert_eq!(signals.0.load(Ordering::Relaxed), 3);
    assert!(current.as_mut().poll(&mut cx).is_ready());
    state.wake();
    assert_eq!(signals.0.load(Ordering::Relaxed), 3);
}

#[test]
fn a_page_kept_alive_outside_the_element_tree_does_not_keep_polling() {
    let state = Frames::default();
    let generation = state.generation.get();
    let token = Rc::new(());
    state.painted.replace(Rc::downgrade(&token));
    assert!(state.can_poll(generation));
    drop(token);
    assert!(!state.can_poll(generation));
    let next = Rc::new(());
    state.painted.replace(Rc::downgrade(&next));
    state.hide();
    assert!(!state.can_poll(generation));
    assert!(!state.can_poll(state.generation.get()));
}

#[test]
fn compare_borrowed_pixels_before_copying_and_move_owned_frames() {
    let state = Frames::default();
    let mut pixels = vec![23_u8; 8];
    let frame = state.changed_frame(0, 0, PageFrame { width: 2, height: 1, bgra: pixels.as_slice().into() }).unwrap();
    pixels[7] = 42;
    assert_eq!(frame.as_bytes()[7], 23);
    state.image.replace(Some(Arc::new(RenderImage::from_frames([frame]))));
    let same = PageFrame { width: 2, height: 1, bgra: [23; 8].as_slice().into() };
    assert!(state.changed_frame(0, 0, same).is_none());
    let reshaped = PageFrame { width: 1, height: 2, bgra: [23; 8].as_slice().into() };
    assert!(state.changed_frame(0, 0, reshaped).is_some());
    let address = pixels.as_ptr();
    let changed = state.changed_frame(0, 0, PageFrame { width: 2, height: 1, bgra: pixels.into() }).unwrap();
    assert_eq!(changed.as_bytes().as_ptr(), address);
    assert_eq!(changed.as_bytes()[7], 42);
}

#[test]
fn only_unchanged_confirmed_idle_pixels_can_skip_a_readback() {
    let state = Frames::default();
    let reply = |v| PageFrame { width: 1, height: 1, bgra: vec![v; 4].into() };
    let image = state.changed_frame(0, 1, reply(7)).unwrap();
    state.idle.set(FAST_READS + 1);
    assert!(!state.reuse_image(1));
    state.image.replace(Some(Arc::new(RenderImage::from_frames([image]))));
    assert!(!state.reuse_image(1));
    assert!(state.changed_frame(0, 1, reply(7)).is_none());
    assert!(state.reuse_image(1) && state.reuse_image(1));
    assert!(!state.reuse_image(2));
    // If the read fails, a return to the old number must still read.
    assert!(!state.reuse_image(1));
    assert!(state.changed_frame(0, 2, reply(7)).is_none());
    assert!(state.reuse_image(2));
    assert!(!state.reuse_image(0));
    assert!(!state.reuse_image(2));
    assert!(state.changed_frame(0, 2, reply(8)).is_some());
    assert!(!state.reuse_image(2));

    assert!(state.changed_frame(0, 2, reply(7)).is_none());
    state.wake();
    assert!(!state.reuse_image(2));
    state.idle.set(FAST_READS);
    assert!(!state.reuse_image(2));
    assert!(state.changed_frame(0, 2, reply(7)).is_none());
    state.idle.set(FAST_READS + 1);
    assert!(state.reuse_image(2));
    let image = state.image.borrow().clone();
    state.hide();
    state.image.replace(image);
    state.idle.set(FAST_READS + 1);
    assert!(state.changed_frame(0, 2, reply(7)).is_none());
    assert!(!state.reuse_image(2));
}

#[test]
fn a_late_reply_survives_leaving_the_tree_but_not_hiding() {
    let state = Frames::default();
    let generation = state.generation.get();
    let token = Rc::new(());
    state.painted.replace(Rc::downgrade(&token));
    drop(token);
    assert!(!state.can_poll(generation));
    let reply = || PageFrame { width: 1, height: 1, bgra: vec![9; 4].into() };
    // The engine has already cleared its dirty flag and will not send these pixels again.
    assert_eq!(state.changed_frame(generation, 0, reply()).unwrap().as_bytes(), [9; 4]);
    state.hide();
    assert!(state.changed_frame(generation, 0, reply()).is_none());
}

#[test]
fn a_revealed_page_is_read_at_once() {
    let state = Frames::default();
    state.idle.set(FAST_READS + 1);
    state.stall_changed(true);
    assert_eq!(state.idle.get(), FAST_READS + 1);
    state.stall_changed(false);
    assert_eq!(state.idle.get(), 0);
}

#[test]
fn a_page_shown_before_paint_inherits_a_stall_but_a_retired_generation_does_not() {
    let state = Frames::default();
    let generation = state.generation.get();
    assert!(!state.can_forward(generation));
    state.before_paint.set(true);
    assert!(state.can_forward(generation));
    let painted = Rc::new(());
    state.painted.replace(Rc::downgrade(&painted));
    state.before_paint.set(false);
    assert!(state.can_forward(generation));
    drop(painted);
    assert!(!state.can_forward(generation));
    state.stalled.set(true);
    state.hide();
    assert!(state.stalled.get());
    assert!(!state.can_forward(state.generation.get()));
    state.before_paint.set(true);
    assert!(!state.can_forward(generation));
    assert!(state.can_forward(state.generation.get()));
}
