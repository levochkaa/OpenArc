//! Puts a window's native views into its accessibility tree.
//!
//! AccessKit answers for the window's content view with GPUI's own elements alone, so what a native view shows (a
//! web page) reaches no assistive technology. The adapter's class of the content view takes these methods over:
//! the shown native views follow GPUI's elements as its children, a point GPUI gives to a native view is looked up
//! there, and the native view with keyboard input says what is focused in it.

use super::{NativeViews, hit_test_native_view, window_state_if_set};
use crate::window::MacWindowState;
use objc2::{
    class, msg_send,
    rc::Retained,
    runtime::{AnyClass, AnyObject, Imp, Sel},
    sel,
};
use objc2_app_kit::NSView;
use objc2_foundation::{NSArray, NSMutableArray, NSPoint};
use parking_lot::Mutex;
use std::{
    ptr,
    rc::Rc,
    sync::atomic::{AtomicUsize, Ordering},
};

type Getter = extern "C-unwind" fn(&AnyObject, Sel) -> *mut AnyObject;
type HitTest = extern "C-unwind" fn(&AnyObject, Sel, NSPoint) -> *mut AnyObject;

static CHILDREN: AtomicUsize = AtomicUsize::new(0);
static FOCUSED: AtomicUsize = AtomicUsize::new(0);
static HIT_TEST: AtomicUsize = AtomicUsize::new(0);

#[link(name = "AppKit", kind = "framework")]
unsafe extern "C" {
    fn NSAccessibilityUnignoredChildren(children: &NSArray) -> *mut NSArray;
}

impl NativeViews {
    /// The containers of the views the last scene showed, from back to front.
    fn shown_containers(&self) -> Vec<Retained<NSView>> {
        self.stacking
            .iter()
            .filter_map(|id| self.shown(*id))
            .map(|attached| attached.container.clone())
            .collect()
    }
}

/// Takes over the class AccessKit gave `content_view`. Windows with content views of one class share it, and
/// AccessKit's methods are the same functions in each of its classes.
///
/// # Safety
///
/// `content_view` is the live content view of a GPUI window whose AccessKit adapter exists, on the main thread.
pub(in crate::window) unsafe fn adopt(content_view: &AnyObject) {
    // `object_getClass`, which key-value observing does not hide. The subclass it makes in turn inherits these.
    let mut class: Option<&'static AnyClass> = Some(content_view.class());
    while let Some(current) = class {
        if current
            .name()
            .to_bytes()
            .starts_with(b"AccessKitSubclassOf")
        {
            break;
        }
        class = current.superclass();
    }
    let Some(class) = class else {
        return;
    };
    let children: Getter = accessibility_children;
    let class = class as *const AnyClass as *mut AnyClass;
    // SAFETY: each replacement keeps its method's types, and the originals are kept to be called.
    unsafe {
        let present = objc2::ffi::method_getImplementation(objc2::ffi::class_getInstanceMethod(
            class,
            sel!(accessibilityChildren),
        ));
        if present.is_some_and(|imp| imp as usize == children as usize) {
            return;
        }
        let replace = |selector: Sel, imp: Imp, types: &std::ffi::CStr| {
            objc2::ffi::class_replaceMethod(class, selector, imp, types.as_ptr())
                .map_or(0, |previous| previous as usize)
        };
        let types = objc2::ffi::class_getInstanceMethod(class, sel!(accessibilityHitTest:));
        let hit_test_types = std::ffi::CStr::from_ptr(objc2::ffi::method_getTypeEncoding(types));
        HIT_TEST.store(
            replace(
                sel!(accessibilityHitTest:),
                std::mem::transmute::<HitTest, Imp>(accessibility_hit_test),
                hit_test_types,
            ),
            Ordering::Relaxed,
        );
        FOCUSED.store(
            replace(
                sel!(accessibilityFocusedUIElement),
                std::mem::transmute::<Getter, Imp>(accessibility_focused),
                c"@@:",
            ),
            Ordering::Relaxed,
        );
        CHILDREN.store(
            replace(
                sel!(accessibilityChildren),
                std::mem::transmute::<Getter, Imp>(children),
                c"@@:",
            ),
            Ordering::Relaxed,
        );
    }
}

/// AccessKit's own answer to a method without arguments.
fn original(slot: &AtomicUsize, this: &AnyObject, selector: Sel) -> *mut AnyObject {
    match slot.load(Ordering::Relaxed) {
        0 => ptr::null_mut(),
        // SAFETY: the slot holds the implementation `adopt` replaced, of this type.
        imp => unsafe { std::mem::transmute::<usize, Getter>(imp)(this, selector) },
    }
}

/// The state of the window whose content view is `this`, unless another view of the class asks.
fn window_state(this: &AnyObject) -> Option<Rc<Mutex<MacWindowState>>> {
    // SAFETY: `this` is a live view on the main thread. A GPUI window's class has the state's ivar; a window of
    // another class, which could host a view AccessKit adapted for someone else, has not and is left alone.
    unsafe {
        let window: *mut AnyObject = msg_send![this, window];
        let window = window.as_ref()?;
        window
            .class()
            .instance_variable(crate::window::WINDOW_STATE_IVAR)?;
        let content_view: *mut AnyObject = msg_send![window, contentView];
        if !ptr::eq(content_view, this) {
            return None;
        }
        window_state_if_set(window)
    }
}

extern "C-unwind" fn accessibility_children(this: &AnyObject, selector: Sel) -> *mut AnyObject {
    let own = original(&CHILDREN, this, selector);
    // AppKit can ask while the state is locked for another call into it.
    let containers = window_state(this)
        .and_then(|state| Some(state.try_lock()?.native_views.shown_containers()))
        .unwrap_or_default();
    if containers.is_empty() {
        return own;
    }
    // SAFETY: `own` is an array or nil, and the containers are live views. A container and a view that say nothing
    // of themselves are replaced by what is in them.
    unsafe {
        let children = NSMutableArray::<AnyObject>::new();
        if !own.is_null() {
            let _: () = msg_send![&*children, addObjectsFromArray: own];
        }
        let containers = NSArray::from_retained_slice(&containers);
        let shown = NSAccessibilityUnignoredChildren(containers.cast_unchecked());
        if !shown.is_null() {
            let _: () = msg_send![&*children, addObjectsFromArray: shown];
        }
        Retained::autorelease_return(children).cast()
    }
}

extern "C-unwind" fn accessibility_hit_test(
    this: &AnyObject,
    selector: Sel,
    point: NSPoint,
) -> *mut AnyObject {
    // SAFETY: the window and its attached views are live, on the main thread.
    unsafe {
        if let Some(state) = window_state(this) {
            let window: *mut AnyObject = msg_send![this, window];
            let position: NSPoint = msg_send![window, convertPointFromScreen: point];
            let view = hit_test_native_view(&state, position).and_then(|id| {
                let lock = state.try_lock()?;
                Some(lock.native_views.shown(id)?.view.clone())
            });
            if let Some(view) = view {
                let hit: *mut AnyObject = msg_send![&*view, accessibilityHitTest: point];
                if !hit.is_null() {
                    return hit;
                }
            }
        }
        match HIT_TEST.load(Ordering::Relaxed) {
            0 => ptr::null_mut(),
            imp => std::mem::transmute::<usize, HitTest>(imp)(this, selector, point),
        }
    }
}

extern "C-unwind" fn accessibility_focused(this: &AnyObject, selector: Sel) -> *mut AnyObject {
    // SAFETY: the window's first responder is live, on the main thread.
    unsafe {
        if let Some(state) = window_state(this) {
            let window: *mut AnyObject = msg_send![this, window];
            let responder: *mut AnyObject = msg_send![window, firstResponder];
            let in_native_view = state
                .try_lock()
                .is_some_and(|lock| lock.native_views.containing(responder).is_some());
            if in_native_view {
                let answers: bool = msg_send![responder, isKindOfClass: class!(NSView)];
                let focused: *mut AnyObject = if answers {
                    msg_send![responder, accessibilityFocusedUIElement]
                } else {
                    ptr::null_mut()
                };
                if !focused.is_null() {
                    return focused;
                }
            }
        }
    }
    original(&FOCUSED, this, selector)
}
