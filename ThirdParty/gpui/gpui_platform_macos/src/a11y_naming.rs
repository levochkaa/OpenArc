//! Names accessibility elements as AppKit's controls name themselves: an element's label is its description
//! (`accessibilityLabel`, AXDescription), as a control without a text title gives it, rather than its title, and
//! an element without a subrole answers none instead of AXUnknown. AccessKit's macOS adapter gives the label as the
//! title and every element a subrole, so its element class (`AccessKitNode`) takes these methods. AppKit notes once
//! per class which attributes it serves, so the class takes them before any client reads an element: a throwaway
//! adapter over the window's view makes the class exist first.
//!
//! Roles follow AppKit's controls too: a switch is a button with the switch subrole, a toggle's value is a number
//! (1 or 0, as `NSButton` gives it), and an element whose explicit role description is AppKit's for a role or
//! subrole AccessKit lacks takes that role (a scroll view's "scroll area") or subrole (the window buttons').

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use objc2::{
    msg_send,
    runtime::{AnyClass, AnyObject, Imp, Sel},
    sel,
};
use objc2_foundation::NSString;

static ADOPTED: AtomicBool = AtomicBool::new(false);
static TITLE: AtomicUsize = AtomicUsize::new(0);
static SUBROLE: AtomicUsize = AtomicUsize::new(0);
static ALLOWED: AtomicUsize = AtomicUsize::new(0);
static VALUE: AtomicUsize = AtomicUsize::new(0);
static NAMES: AtomicUsize = AtomicUsize::new(0);
static ROLE: AtomicUsize = AtomicUsize::new(0);
static ROLE_DESCRIPTION: AtomicUsize = AtomicUsize::new(0);
static ACCESSIBILITY_VALUE: AtomicUsize = AtomicUsize::new(0);

thread_local! {
    /// Set while the element's role description is read: the base class derives one from the role and subrole,
    /// which must then answer AccessKit's own.
    static READING_DESCRIPTION: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// AppKit's roles and subroles for role descriptions AccessKit has no role for, as an element sets them explicitly.
const ROLES_BY_DESCRIPTION: &[(&str, &str)] = &[("scroll area", "AXScrollArea")];
const SUBROLES_BY_DESCRIPTION: &[(&str, &str)] = &[
    ("close button", "AXCloseButton"),
    ("minimize button", "AXMinimizeButton"),
    ("full screen button", "AXFullScreenButton"),
    ("zoom button", "AXZoomButton"),
];

type Getter = unsafe extern "C-unwind" fn(&AnyObject, Sel) -> *mut AnyObject;
type Allowed = unsafe extern "C-unwind" fn(&AnyObject, Sel, Sel) -> bool;
type Value = unsafe extern "C-unwind" fn(&AnyObject, Sel, *mut AnyObject) -> *mut AnyObject;

/// `NSAccessibilityElement`'s own implementation of `selector`, which serves attributes from their getters.
fn base(selector: Sel) -> usize {
    let Some(class) = AnyClass::get(c"NSAccessibilityElement") else {
        return 0;
    };
    // SAFETY: a registered class and selector.
    unsafe {
        let method = objc2::ffi::class_getInstanceMethod(class, selector);
        if method.is_null() {
            return 0;
        }
        objc2::ffi::method_getImplementation(method).map_or(0, |imp| imp as usize)
    }
}

fn original<T: Copy>(slot: &AtomicUsize) -> Option<T> {
    let address = slot.load(Ordering::Relaxed);
    // SAFETY: the slot holds a function pointer of type `T` stored by `adopt`, or zero.
    (address != 0).then(|| unsafe { std::mem::transmute_copy::<usize, T>(&address) })
}

/// The label AccessKit gives as the title.
unsafe fn label(this: &AnyObject) -> *mut AnyObject {
    match original::<Getter>(&TITLE) {
        // SAFETY: AccessKit's own `accessibilityTitle`, on its element.
        Some(title) => unsafe { title(this, sel!(accessibilityTitle)) },
        None => std::ptr::null_mut(),
    }
}

extern "C-unwind" fn accessibility_title(_: &AnyObject, _: Sel) -> *mut AnyObject {
    std::ptr::null_mut()
}

extern "C-unwind" fn accessibility_label(this: &AnyObject, _: Sel) -> *mut AnyObject {
    // SAFETY: `this` is a live AccessKit element; the string is autoreleased by AccessKit.
    unsafe { label(this) }
}

/// Whether `string`, an `NSString` or null, is `text`.
fn is_text(string: *mut AnyObject, text: &str) -> bool {
    // SAFETY: a non-null `string` is an `NSString`.
    !string.is_null() && unsafe { msg_send![&*string, isEqualToString: &*NSString::from_str(text)] }
}

/// `text` as an autoreleased `NSString`, for a getter to return.
fn autoreleased(text: &str) -> *mut AnyObject {
    objc2::rc::Retained::autorelease_return(NSString::from_str(text)).cast()
}

/// AccessKit's own subrole of the element, null for none.
fn accesskit_subrole(this: &AnyObject) -> *mut AnyObject {
    let Some(subrole) = original::<Getter>(&SUBROLE) else {
        return std::ptr::null_mut();
    };
    // SAFETY: AccessKit's own `accessibilitySubrole`, on its element.
    let answer = unsafe { subrole(this, sel!(accessibilitySubrole)) };
    if is_text(answer, "AXUnknown") {
        std::ptr::null_mut()
    } else {
        answer
    }
}

/// The role or subrole AppKit has for the element's explicit role description, if any.
fn by_description(
    this: &AnyObject,
    table: &'static [(&'static str, &'static str)],
) -> Option<&'static str> {
    if READING_DESCRIPTION.with(|reading| reading.get()) {
        return None;
    }
    let description = original::<Getter>(&ROLE_DESCRIPTION)?;
    READING_DESCRIPTION.with(|reading| reading.set(true));
    // SAFETY: AccessKit's own `accessibilityRoleDescription`, on its element.
    let answer = unsafe { description(this, sel!(accessibilityRoleDescription)) };
    READING_DESCRIPTION.with(|reading| reading.set(false));
    table
        .iter()
        .find(|(description, _)| is_text(answer, description))
        .map(|(_, found)| *found)
}

extern "C-unwind" fn accessibility_role(this: &AnyObject, _: Sel) -> *mut AnyObject {
    let Some(role) = original::<Getter>(&ROLE) else {
        return std::ptr::null_mut();
    };
    // SAFETY: AccessKit's own `accessibilityRole`, on its element.
    let answer = unsafe { role(this, sel!(accessibilityRole)) };
    // A switch is a button, as `NSSwitch` is.
    if is_text(answer, "AXCheckBox") && is_text(accesskit_subrole(this), "AXSwitch") {
        return autoreleased("AXButton");
    }
    if is_text(answer, "AXUnknown")
        && let Some(role) = by_description(this, ROLES_BY_DESCRIPTION)
    {
        return autoreleased(role);
    }
    answer
}

/// A toggle's value as a number, as AppKit's buttons give it, where AccessKit gives a boolean.
extern "C-unwind" fn accessibility_value(this: &AnyObject, _: Sel) -> *mut AnyObject {
    let Some(value) = original::<Getter>(&ACCESSIBILITY_VALUE) else {
        return std::ptr::null_mut();
    };
    // SAFETY: AccessKit's own `accessibilityValue`, on its element.
    let answer = unsafe { value(this, sel!(accessibilityValue)) };
    if answer.is_null() {
        return answer;
    }
    // SAFETY: `NSNumber`'s booleans are the two shared `CFBoolean`s; a new number is autoreleased.
    unsafe {
        let number = objc2::class!(NSNumber);
        let yes: *mut AnyObject = msg_send![number, numberWithBool: true];
        let no: *mut AnyObject = msg_send![number, numberWithBool: false];
        if answer == yes || answer == no {
            return msg_send![number, numberWithInteger: isize::from(answer == yes)];
        }
    }
    answer
}

extern "C-unwind" fn accessibility_subrole(this: &AnyObject, _: Sel) -> *mut AnyObject {
    let answer = accesskit_subrole(this);
    if !answer.is_null() {
        return answer;
    }
    by_description(this, SUBROLES_BY_DESCRIPTION).map_or(std::ptr::null_mut(), autoreleased)
}

/// The legacy entry point the accessibility server reads attributes through: AXDescription is the label, AccessKit
/// answers its braille attributes, and the base class every other from its getter.
extern "C-unwind" fn attribute_value(
    this: &AnyObject,
    _: Sel,
    attribute: *mut AnyObject,
) -> *mut AnyObject {
    if attribute.is_null() {
        return std::ptr::null_mut();
    }
    // SAFETY: the attribute is an `NSString`.
    let is = |name: &str| -> bool {
        unsafe { msg_send![&*attribute, isEqualToString: &*NSString::from_str(name)] }
    };
    if is("AXDescription") {
        // SAFETY: `this` is a live AccessKit element.
        return unsafe { label(this) };
    }
    let slot = if is("AXBrailleLabel") || is("AXBrailleRoleDescription") {
        &VALUE
    } else {
        &NAMES_BASE_VALUE
    };
    match original::<Value>(slot) {
        // SAFETY: an implementation of `accessibilityAttributeValue:` for this element's class or its base.
        Some(value) => unsafe { value(this, sel!(accessibilityAttributeValue:), attribute) },
        None => std::ptr::null_mut(),
    }
}

static NAMES_BASE_VALUE: AtomicUsize = AtomicUsize::new(0);

/// The attributes served: the base class's, with AXDescription for an element with a label.
extern "C-unwind" fn attribute_names(this: &AnyObject, _: Sel) -> *mut AnyObject {
    let Some(names) = original::<Getter>(&NAMES) else {
        return std::ptr::null_mut();
    };
    // SAFETY: the base class's `accessibilityAttributeNames`, on this element.
    let list = unsafe { names(this, sel!(accessibilityAttributeNames)) };
    // SAFETY: `this` is a live AccessKit element.
    if list.is_null() || unsafe { label(this) }.is_null() {
        return list;
    }
    // SAFETY: the list is an `NSArray`; the new one is autoreleased.
    unsafe {
        let description = NSString::from_str("AXDescription");
        let contains: bool = msg_send![&*list, containsObject: &*description];
        if contains {
            return list;
        }
        msg_send![&*list, arrayByAddingObject: &*description]
    }
}

extern "C-unwind" fn is_selector_allowed(this: &AnyObject, _: Sel, selector: Sel) -> bool {
    if selector == sel!(accessibilityAttributeValue:)
        || selector == sel!(accessibilityAttributeNames)
    {
        return true;
    }
    if selector == sel!(accessibilityLabel) {
        // SAFETY: `this` is a live AccessKit element.
        return !unsafe { label(this) }.is_null();
    }
    match original::<Allowed>(&ALLOWED) {
        // SAFETY: AccessKit's own `isAccessibilitySelectorAllowed:`, on its element.
        Some(allowed) => unsafe { allowed(this, sel!(isAccessibilitySelectorAllowed:), selector) },
        None => false,
    }
}

struct Placeholder;

impl accesskit::ActivationHandler for Placeholder {
    fn request_initial_tree(&mut self) -> Option<accesskit::TreeUpdate> {
        let root = accesskit::NodeId(0);
        Some(accesskit::TreeUpdate {
            nodes: vec![(root, accesskit::Node::new(accesskit::Role::Window))],
            tree: Some(accesskit::TreeInfo::new(root)),
            tree_id: accesskit::TreeId::ROOT,
            focus: root,
        })
    }
}

impl accesskit::ActionHandler for Placeholder {
    fn do_action(&mut self, _: accesskit::ActionRequest) {}
}

/// Before the window's adapter serves any client: makes AccessKit register its element class with a throwaway
/// adapter over `view` (an `NSView`), then takes the class over.
///
/// # Safety
/// `view` is a live view, on the main thread.
pub(crate) unsafe fn prepare(view: *mut std::ffi::c_void) {
    if ADOPTED.load(Ordering::Relaxed) {
        return;
    }
    if AnyClass::get(c"AccessKitNode").is_none() {
        // SAFETY: as the caller promises; the adapter and its one element go at once.
        let mut adapter = unsafe { accesskit_macos::Adapter::new(view, false, Placeholder) };
        adapter.view_children(&mut Placeholder);
    }
    adopt();
}

/// Takes over AccessKit's element class once it is registered.
pub(crate) fn adopt() {
    if ADOPTED.load(Ordering::Relaxed) {
        return;
    }
    let Some(class) = AnyClass::get(c"AccessKitNode") else {
        return;
    };
    ADOPTED.store(true, Ordering::Relaxed);
    let class = class as *const AnyClass as *mut AnyClass;
    // SAFETY: the class is AccessKit's `NSAccessibilityElement` subclass; each replacement keeps its method's types,
    // and the originals are kept to be called.
    unsafe {
        let replace = |selector: Sel, imp: Imp, types: &std::ffi::CStr| {
            objc2::ffi::class_replaceMethod(class, selector, imp, types.as_ptr())
                .map_or(0, |previous| previous as usize)
        };
        let title: extern "C-unwind" fn(&AnyObject, Sel) -> *mut AnyObject = accessibility_title;
        TITLE.store(
            replace(
                sel!(accessibilityTitle),
                std::mem::transmute::<_, Imp>(title),
                c"@@:",
            ),
            Ordering::Relaxed,
        );
        let subrole: extern "C-unwind" fn(&AnyObject, Sel) -> *mut AnyObject =
            accessibility_subrole;
        SUBROLE.store(
            replace(
                sel!(accessibilitySubrole),
                std::mem::transmute::<_, Imp>(subrole),
                c"@@:",
            ),
            Ordering::Relaxed,
        );
        let description =
            objc2::ffi::class_getInstanceMethod(class, sel!(accessibilityRoleDescription));
        if !description.is_null() {
            ROLE_DESCRIPTION.store(
                objc2::ffi::method_getImplementation(description).map_or(0, |imp| imp as usize),
                Ordering::Relaxed,
            );
        }
        let role: extern "C-unwind" fn(&AnyObject, Sel) -> *mut AnyObject = accessibility_role;
        ROLE.store(
            replace(
                sel!(accessibilityRole),
                std::mem::transmute::<_, Imp>(role),
                c"@@:",
            ),
            Ordering::Relaxed,
        );
        let value: extern "C-unwind" fn(&AnyObject, Sel) -> *mut AnyObject = accessibility_value;
        ACCESSIBILITY_VALUE.store(
            replace(
                sel!(accessibilityValue),
                std::mem::transmute::<_, Imp>(value),
                c"@@:",
            ),
            Ordering::Relaxed,
        );
        let allowed: extern "C-unwind" fn(&AnyObject, Sel, Sel) -> bool = is_selector_allowed;
        ALLOWED.store(
            replace(
                sel!(isAccessibilitySelectorAllowed:),
                std::mem::transmute::<_, Imp>(allowed),
                c"B@::",
            ),
            Ordering::Relaxed,
        );
        let label: extern "C-unwind" fn(&AnyObject, Sel) -> *mut AnyObject = accessibility_label;
        replace(
            sel!(accessibilityLabel),
            std::mem::transmute::<_, Imp>(label),
            c"@@:",
        );
        NAMES_BASE_VALUE.store(base(sel!(accessibilityAttributeValue:)), Ordering::Relaxed);
        NAMES.store(base(sel!(accessibilityAttributeNames)), Ordering::Relaxed);
        let value: extern "C-unwind" fn(&AnyObject, Sel, *mut AnyObject) -> *mut AnyObject =
            attribute_value;
        VALUE.store(
            replace(
                sel!(accessibilityAttributeValue:),
                std::mem::transmute::<_, Imp>(value),
                c"@@:@",
            ),
            Ordering::Relaxed,
        );
        let names: extern "C-unwind" fn(&AnyObject, Sel) -> *mut AnyObject = attribute_names;
        replace(
            sel!(accessibilityAttributeNames),
            std::mem::transmute::<_, Imp>(names),
            c"@@:",
        );
    }
}
