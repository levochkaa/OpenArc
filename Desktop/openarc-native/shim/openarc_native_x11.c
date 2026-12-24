// The X11 window a page sits in inside a GPUI window on Linux. GPUI's window has a 32-bit ARGB visual, and
// an engine makes its page window with the screen's default visual, which X refuses as a direct child of a
// window of another depth; this holder has the default visual, the screen's colormap and a border pixel, which X
// allows, and the engine's window goes inside it.

#include <X11/Xatom.h>
#include <X11/Xlib.h>
#include <X11/Xlib-xcb.h>
#include <X11/Xutil.h>
#include <X11/extensions/shape.h>
#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

static Display* g_display;

static Display* HolderDisplay(void) {
  if (!g_display) {
    // The Wayland shell can inherit DISPLAY from XWayland. It owns no X windows.
    const char* wayland = getenv("WAYLAND_DISPLAY");
    if (wayland && *wayland) return NULL;
    g_display = XOpenDisplay(NULL);
  }
  return g_display;
}

uint64_t oa_native_x11_holder_create(uint64_t parent) {
  Display* display = HolderDisplay();
  if (!display) {
    return 0;
  }
  const int screen = DefaultScreen(display);
  XSetWindowAttributes attributes = {0};
  attributes.colormap = DefaultColormap(display, screen);
  attributes.border_pixel = 0;
  attributes.background_pixel = WhitePixel(display, screen);
  const Window holder =
      XCreateWindow(display, (Window)parent, 0, 0, 1, 1, 0, DefaultDepth(display, screen), InputOutput,
                    DefaultVisual(display, screen), CWColormap | CWBorderPixel | CWBackPixel, &attributes);
  // The engine creates its child on a different X connection. Wait until the server
  // has created the parent, or the child can fail with BadWindow.
  XSync(display, False);
  return (uint64_t)holder;
}

/// Gives the holder, and so the page inside, rounded corners of `radius` device pixels where `corners` says (1 top
/// left, 2 top right, 4 bottom left, 8 bottom right; the others stay square): one rectangle per row of the corner
/// arcs and one for the middle. What shows of the holder begins at `left` and `top`.
static void RoundCorners(Display* display, Window holder, int left, int top, int width, int height, int radius,
                         int corners) {
  if (radius * 2 > width || radius * 2 > height) {
    radius = 0;
  }
  XRectangle* rows = calloc((size_t)radius * 2 + 1, sizeof(XRectangle));
  if (!rows) {
    return;
  }
  int count = 0;
  for (int row = 0; row < radius; row++) {
    // The arc's inset at the middle of this row.
    const double dy = radius - row - 0.5;
    const int inset = (int)lround(radius - sqrt((double)radius * radius - dy * dy));
    const int top_left = corners & 1 ? inset : 0;
    const int top_right = corners & 2 ? inset : 0;
    const int bottom_left = corners & 4 ? inset : 0;
    const int bottom_right = corners & 8 ? inset : 0;
    const XRectangle top = {(short)top_left, (short)row, (unsigned short)(width - top_left - top_right), 1};
    const XRectangle bottom = {(short)bottom_left, (short)(height - 1 - row),
                               (unsigned short)(width - bottom_left - bottom_right), 1};
    rows[count++] = top;
    rows[count++] = bottom;
  }
  const XRectangle middle = {0, (short)radius, (unsigned short)width, (unsigned short)(height - radius * 2)};
  rows[count++] = middle;
  XShapeCombineRectangles(display, holder, ShapeBounding, left, top, rows, count, ShapeSet, Unsorted);
  free(rows);
}

/// The engine's window in `holder`, 0 before it made one.
static Window BottomChild(Display* display, Window holder) {
  Window root = 0;
  Window parent = 0;
  Window* children = NULL;
  unsigned count = 0;
  Window child = 0;
  if (XQueryTree(display, holder, &root, &parent, &children, &count) && count > 0) {
    child = children[0];
  }
  if (children) {
    XFree(children);
  }
  return child;
}

/// Places the holder in its parent in device pixels, with the corners `corners` names (as `RoundCorners` takes
/// them) rounded by `radius` device pixels and `count` rectangles (x, y, width, height in device pixels from the
/// holder's top left, four ints each) cut out of it, where the window draws over the page; an empty size takes it
/// off the screen. `page` (x, y, width, height in device pixels from the place's top left), unless NULL, is where the
/// engine's window goes: the holder is as large as it and shows only the place. While one edge of the place moves no
/// window does, as the server drops the part of a window's picture that leaves the screen even for a moment.
void oa_native_x11_holder_place(uint64_t holder, int x, int y, int width, int height, int radius, int corners,
                                const int* holes, int count, const int* page) {
  Display* display = HolderDisplay();
  if (!display || !holder) {
    return;
  }
  if (width <= 0 || height <= 0) {
    XUnmapWindow(display, (Window)holder);
  } else {
    const Window child = page ? BottomChild(display, (Window)holder) : 0;
    const int left = page ? -page[0] : 0;
    const int top = page ? -page[1] : 0;
    XMoveResizeWindow(display, (Window)holder, x - left, y - top, (unsigned)(page ? page[2] : width),
                      (unsigned)(page ? page[3] : height));
    if (child) {
      // The engine closes its window on a connection of its own, maybe just now: its error is nobody's.
      xcb_connection_t* connection = XGetXCBConnection(display);
      const uint32_t values[] = {0, 0, (uint32_t)page[2], (uint32_t)page[3]};
      const xcb_void_cookie_t moved = xcb_configure_window_checked(
          connection, (xcb_window_t)child,
          XCB_CONFIG_WINDOW_X | XCB_CONFIG_WINDOW_Y | XCB_CONFIG_WINDOW_WIDTH | XCB_CONFIG_WINDOW_HEIGHT, values);
      xcb_discard_reply(connection, moved.sequence);
    }
    RoundCorners(display, (Window)holder, left, top, width, height, radius, corners);
    if (holes && count > 0) {
      XRectangle* cut = calloc((size_t)count, sizeof(XRectangle));
      if (cut) {
        for (int index = 0; index < count; index++) {
          const int* hole = holes + index * 4;
          const XRectangle rectangle = {(short)hole[0], (short)hole[1], (unsigned short)hole[2],
                                        (unsigned short)hole[3]};
          cut[index] = rectangle;
        }
        XShapeCombineRectangles(display, (Window)holder, ShapeBounding, left, top, cut, count, ShapeSubtract,
                                Unsorted);
        free(cut);
      }
    }
    XMapWindow(display, (Window)holder);
  }
  XFlush(display);
}

/// X11 starts key dispatch at the pointer's child when the top-level window has focus. While a
/// field in that window owns the keyboard, let input pass through the page without changing its shape.
void oa_native_x11_holder_pass_input(uint64_t holder, int pass) {
  Display* display = HolderDisplay();
  if (!display || !holder) {
    return;
  }
  if (pass) {
    XShapeCombineRectangles(display, (Window)holder, ShapeInput, 0, 0, NULL, 0, ShapeSet, Unsorted);
  } else {
    XShapeCombineMask(display, (Window)holder, ShapeInput, 0, 0, None, ShapeSet);
  }
  XFlush(display);
}

// GPUI may have destroyed the parent already. Check only these requests on our Xlib connection.
// A process-wide XSetErrorHandler would also consume unrelated errors from other clients or earlier requests.
static int CheckDetach(xcb_connection_t* connection, xcb_void_cookie_t request, xcb_window_t holder) {
  xcb_generic_error_t* error = xcb_request_check(connection, request);
  if (error) {
    if (error->error_code != XCB_WINDOW || error->resource_id != holder) {
      fprintf(stderr, "X11 holder detach: request %u, error %u, resource %#x\n", error->major_code,
              error->error_code, error->resource_id);
    }
    free(error);
    return 0;
  }
  return !xcb_connection_has_error(connection);
}

/// Move the holder and its live engine child together. The checked move determines ownership, even
/// if unmap failed. A rejected move can leave the holder hidden, so the old surface must lay it out again.
int oa_native_x11_holder_reparent(uint64_t holder, uint64_t parent) {
  Display* display = HolderDisplay();
  if (display && holder && parent) {
    XFlush(display);
    xcb_connection_t* connection = XGetXCBConnection(display);
    xcb_void_cookie_t unmap = xcb_unmap_window_checked(connection, (xcb_window_t)holder);
    xcb_void_cookie_t move =
        xcb_reparent_window_checked(connection, (xcb_window_t)holder, (xcb_window_t)parent, 0, 0);
    // Complete the move before GPUI destroys its parent. The reply also covers the earlier unmap.
    int moved = CheckDetach(connection, move, (xcb_window_t)holder);
    CheckDetach(connection, unmap, (xcb_window_t)holder);
    return moved;
  }
  return 0;
}

/// Keep the engine child alive through an asynchronous close, even if GPUI destroys its parent.
void oa_native_x11_holder_release(uint64_t holder) {
  Display* display = HolderDisplay();
  if (display && holder) {
    oa_native_x11_holder_reparent(holder, (uint64_t)DefaultRootWindow(display));
  }
}

/// Whether `window` is `ancestor` or inside it.
static int IsWithin(Display* display, Window window, Window ancestor) {
  while (window && window != PointerRoot) {
    if (window == ancestor) {
      return 1;
    }
    Window root = 0;
    Window parent = 0;
    Window* children = NULL;
    unsigned count = 0;
    if (!XQueryTree(display, window, &root, &parent, &children, &count)) {
      return 0;
    }
    if (children) {
      XFree(children);
    }
    if (parent == root) {
      return 0;
    }
    window = parent;
  }
  return 0;
}

// With no window manager there is nobody to process _NET_ACTIVE_WINDOW.
// Place the requested owner immediately behind its command bar.
void oa_native_x11_stack_popup_owner(uint64_t popup, uint64_t owner) {
  Display* display = HolderDisplay();
  if (display && owner && popup) {
    XWindowChanges changes = {.sibling = (Window)popup, .stack_mode = Below};
    XConfigureWindow(display, (Window)owner, CWSibling | CWStackMode, &changes);
    XFlush(display);
  }
}

// Without a window manager, the popup may have taken focus from another
// browser window. Only hand it to the owner if the popup still has it.
void oa_native_x11_return_popup_focus(uint64_t popup, uint64_t owner) {
  Display* display = HolderDisplay();
  if (!display || !owner || !popup) {
    return;
  }
  Window focus = 0;
  int revert = 0;
  XWindowAttributes attributes;
  if (XGetWindowAttributes(display, (Window)owner, &attributes) && attributes.map_state == IsViewable &&
      XGetInputFocus(display, &focus, &revert) && focus == (Window)popup) {
    XSetInputFocus(display, (Window)owner, RevertToParent, CurrentTime);
    // GPUI checks for retained focus on its own connection before closing.
    XSync(display, False);
  }
}

/// Gives keyboard focus held inside the holder (by its page) to the holder's parent, the GPUI window. A
/// closing page's window takes the focus with it and X leaves it with no window.
void oa_native_x11_holder_yield_focus(uint64_t holder) {
  Display* display = HolderDisplay();
  if (!display || !holder) {
    return;
  }
  Window focus = 0;
  int revert = 0;
  XGetInputFocus(display, &focus, &revert);
  if (IsWithin(display, focus, (Window)holder)) {
    Window root = 0;
    Window parent = 0;
    Window* children = NULL;
    unsigned count = 0;
    if (XQueryTree(display, (Window)holder, &root, &parent, &children, &count)) {
      if (children) {
        XFree(children);
      }
      XSetInputFocus(display, parent, RevertToParent, CurrentTime);
      XFlush(display);
    }
  }
}

void oa_native_x11_holder_destroy(uint64_t holder) {
  Display* display = HolderDisplay();
  if (display && holder) {
    XFlush(display);
    xcb_connection_t* connection = XGetXCBConnection(display);
    // DestroyWindow's only core protocol error is BadWindow. Discard this exact request's reply
    // without waiting for the server or changing the error handler on any display.
    xcb_void_cookie_t destroy = xcb_destroy_window_checked(connection, (xcb_window_t)holder);
    xcb_discard_reply(connection, destroy.sequence);
    xcb_flush(connection);
  }
}

/// The X server reports 1 for down, 0 for up, -1 without a display.
static int ModifierDown(unsigned int modifier) {
  Display* display = HolderDisplay();
  if (!display) {
    return -1;
  }
  Window root = 0;
  Window child = 0;
  int root_x = 0;
  int root_y = 0;
  int x = 0;
  int y = 0;
  unsigned int mask = 0;
  if (!XQueryPointer(display, DefaultRootWindow(display), &root, &child, &root_x, &root_y, &x, &y, &mask)) {
    return -1;
  }
  return (mask & modifier) ? 1 : 0;
}

int oa_native_x11_control_down(void) {
  return ModifierDown(ControlMask);
}

int oa_native_x11_shift_down(void) {
  return ModifierDown(ShiftMask);
}

// Developer Tools docked beside the page (`src/devtools_other.rs`): the window the Chrome engine opens a page's
// tools in goes inside a holder in the browser window, its own title bar and edges cut away.

static int IgnoreErrors(Display* display, XErrorEvent* error) {
  (void)display;
  (void)error;
  return 0;
}

/// Whether another window has the keyboard: neither `window` nor one inside it.
int oa_native_x11_keyboard_is_elsewhere(uint64_t window) {
  Display* display = HolderDisplay();
  if (!display || !window) {
    return 0;
  }
  // The window with the keyboard can close meanwhile.
  int (*previous)(Display*, XErrorEvent*) = XSetErrorHandler(IgnoreErrors);
  Window focus = None;
  int revert = 0;
  XGetInputFocus(display, &focus, &revert);
  const int elsewhere = focus != None && focus != PointerRoot && !IsWithin(display, focus, (Window)window);
  XSetErrorHandler(previous);
  return elsewhere;
}

/// Where the holder stands in its parent now, as the X server has it: x, y, width and height in device pixels.
/// Returns 0 for a holder that is not mapped.
int oa_native_x11_holder_frame(uint64_t holder, int* frame) {
  Display* display = HolderDisplay();
  if (!display || !holder) {
    return 0;
  }
  int (*previous)(Display*, XErrorEvent*) = XSetErrorHandler(IgnoreErrors);
  XWindowAttributes attributes;
  // What shows of the holder is its shape, which leaves a page's window larger than the page in place.
  int shaped = 0;
  int clipped = 0;
  int ignored = 0;
  unsigned ignored_size = 0;
  int left = 0;
  int top = 0;
  unsigned width = 0;
  unsigned height = 0;
  const int found = XGetWindowAttributes(display, (Window)holder, &attributes) && attributes.map_state != IsUnmapped &&
                    XShapeQueryExtents(display, (Window)holder, &shaped, &left, &top, &width, &height, &clipped,
                                       &ignored, &ignored, &ignored_size, &ignored_size);
  XSetErrorHandler(previous);
  if (!found) {
    return 0;
  }
  frame[0] = attributes.x + left;
  frame[1] = attributes.y + top;
  frame[2] = (int)width;
  frame[3] = (int)height;
  return 1;
}

/// The value of a CARDINAL property of `window`, up to `count` of them; how many it has.
static int CardinalProperty(Display* display, Window window, const char* name, long* values, int count) {
  Atom type = 0;
  int format = 0;
  unsigned long items = 0;
  unsigned long after = 0;
  unsigned char* data = NULL;
  if (XGetWindowProperty(display, window, XInternAtom(display, name, False), 0, count, False, XA_CARDINAL, &type,
                         &format, &items, &after, &data) != Success ||
      !data) {
    return 0;
  }
  const int found = format == 32 ? (int)(items < (unsigned long)count ? items : (unsigned long)count) : 0;
  for (int index = 0; index < found; index++) {
    values[index] = ((long*)data)[index];
  }
  XFree(data);
  return found;
}

/// Whether `window` is a shown window of this process: its _NET_WM_PID names it.
static int IsOwnShownWindow(Display* display, Window window) {
  long pid = 0;
  if (CardinalProperty(display, window, "_NET_WM_PID", &pid, 1) != 1 || pid != (long)getpid()) {
    return 0;
  }
  XWindowAttributes attributes;
  return XGetWindowAttributes(display, window, &attributes) && attributes.map_state == IsViewable;
}

/// Adds this process's shown windows among `window`'s children, three levels down (a window manager's frame holds
/// the client, KWin's through a wrapper window between them), to `windows`.
static void CollectOwnWindows(Display* display, Window window, int depth, uint64_t* windows, int capacity,
                              int* count) {
  Window root = 0;
  Window parent = 0;
  Window* children = NULL;
  unsigned found = 0;
  if (!XQueryTree(display, window, &root, &parent, &children, &found)) {
    return;
  }
  for (unsigned index = 0; index < found && *count < capacity; index++) {
    if (IsOwnShownWindow(display, children[index])) {
      windows[(*count)++] = children[index];
    } else if (depth > 0) {
      CollectOwnWindows(display, children[index], depth - 1, windows, capacity, count);
    }
  }
  if (children) {
    XFree(children);
  }
}

/// This process's shown top-level windows (the tools among them), at most `capacity`; how many.
int oa_native_x11_tool_windows(uint64_t* windows, int capacity) {
  Display* display = HolderDisplay();
  if (!display) {
    return 0;
  }
  int (*previous)(Display*, XErrorEvent*) = XSetErrorHandler(IgnoreErrors);
  int count = 0;
  CollectOwnWindows(display, DefaultRootWindow(display), 2, windows, capacity, &count);
  XSync(display, False);
  XSetErrorHandler(previous);
  return count;
}

/// The window's title in UTF-8 (_NET_WM_NAME, else WM_NAME), at most `capacity` bytes; its length.
int oa_native_x11_window_title(uint64_t window, char* title, int capacity) {
  Display* display = HolderDisplay();
  if (!display || capacity <= 0) {
    return 0;
  }
  int (*previous)(Display*, XErrorEvent*) = XSetErrorHandler(IgnoreErrors);
  int length = 0;
  Atom type = 0;
  int format = 0;
  unsigned long items = 0;
  unsigned long after = 0;
  unsigned char* data = NULL;
  if (XGetWindowProperty(display, (Window)window, XInternAtom(display, "_NET_WM_NAME", False), 0, capacity / 4 + 1,
                         False, XInternAtom(display, "UTF8_STRING", False), &type, &format, &items, &after,
                         &data) == Success &&
      data && format == 8) {
    length = (int)(items < (unsigned long)capacity ? items : (unsigned long)capacity);
    memcpy(title, data, (size_t)length);
  } else {
    char* name = NULL;
    if (XFetchName(display, (Window)window, &name) && name) {
      length = (int)strnlen(name, (size_t)capacity);
      memcpy(title, name, (size_t)length);
      XFree(name);
    }
  }
  if (data) {
    XFree(data);
  }
  XSync(display, False);
  XSetErrorHandler(previous);
  return length;
}

/// Whether the window still exists.
int oa_native_x11_window_exists(uint64_t window) {
  Display* display = HolderDisplay();
  if (!display || !window) {
    return 0;
  }
  int (*previous)(Display*, XErrorEvent*) = XSetErrorHandler(IgnoreErrors);
  XWindowAttributes attributes;
  const Status status = XGetWindowAttributes(display, (Window)window, &attributes);
  XSync(display, False);
  XSetErrorHandler(previous);
  return status != 0;
}

/// How far the tools' page lies inside their window, in device pixels (left, top, right, bottom): the shadow
/// Chrome draws around its own frame (_GTK_FRAME_EXTENTS: left, right, top, bottom) and its title bar.
void oa_native_x11_tools_insets(uint64_t tools, int* insets) {
  Display* display = HolderDisplay();
  insets[0] = insets[1] = insets[2] = insets[3] = 0;
  if (!display) {
    return;
  }
  int (*previous)(Display*, XErrorEvent*) = XSetErrorHandler(IgnoreErrors);
  long extents[4] = {0, 0, 0, 0};
  if (CardinalProperty(display, (Window)tools, "_GTK_FRAME_EXTENTS", extents, 4) == 4) {
    insets[0] = (int)extents[0];
    insets[1] = (int)extents[2];
    insets[2] = (int)extents[1];
    insets[3] = (int)extents[3];
  }
  XSync(display, False);
  XSetErrorHandler(previous);
}

/// Puts the tools inside `holder` at `x`, `y` (negative: their frame outside the holder) and `width` x `height`.
void oa_native_x11_tools_dock(uint64_t tools, uint64_t holder, int x, int y, int width, int height) {
  Display* display = HolderDisplay();
  if (!display || !tools || !holder || width <= 0 || height <= 0) {
    return;
  }
  int (*previous)(Display*, XErrorEvent*) = XSetErrorHandler(IgnoreErrors);
  Window root = 0;
  Window parent = 0;
  Window* children = NULL;
  unsigned count = 0;
  if (XQueryTree(display, (Window)tools, &root, &parent, &children, &count)) {
    if (children) {
      XFree(children);
    }
    if (parent != (Window)holder) {
      XReparentWindow(display, (Window)tools, (Window)holder, x, y);
    }
  }
  XMoveResizeWindow(display, (Window)tools, x, y, (unsigned)width, (unsigned)height);
  XMapWindow(display, (Window)tools);
  XSync(display, False);
  XSetErrorHandler(previous);
}

/// A window of the shell's that never shows: tools the Chrome engine hands over wait in it, mapped by Chrome but out
/// of sight and out of the window manager's hands, until the shell docks them.
static Window ParkingWindow(Display* display) {
  static Window parking = 0;
  if (!parking) {
    XSetWindowAttributes attributes;
    memset(&attributes, 0, sizeof attributes);
    attributes.override_redirect = True;
    parking = XCreateWindow(display, DefaultRootWindow(display), -10, -10, 1, 1, 0, CopyFromParent, InputOutput,
                            CopyFromParent, CWOverrideRedirect, &attributes);
  }
  return parking;
}

/// Moves tools the Chrome engine is about to show into the parking window, before Chrome maps them.
void oa_native_x11_tools_park(uint64_t tools) {
  Display* display = HolderDisplay();
  if (!display || !tools) {
    return;
  }
  int (*previous)(Display*, XErrorEvent*) = XSetErrorHandler(IgnoreErrors);
  XReparentWindow(display, (Window)tools, ParkingWindow(display), 0, 0);
  XSync(display, False);
  XSetErrorHandler(previous);
}

/// Gives parked tools back to the root window, as a window of their own.
void oa_native_x11_tools_unpark(uint64_t tools) {
  Display* display = HolderDisplay();
  if (!display || !tools) {
    return;
  }
  int (*previous)(Display*, XErrorEvent*) = XSetErrorHandler(IgnoreErrors);
  Window root = 0;
  Window parent = 0;
  Window* children = NULL;
  unsigned count = 0;
  if (XQueryTree(display, (Window)tools, &root, &parent, &children, &count)) {
    if (children) {
      XFree(children);
    }
    if (parent == ParkingWindow(display)) {
      XReparentWindow(display, (Window)tools, root, 80, 80);
      XMapWindow(display, (Window)tools);
    }
  }
  XSync(display, False);
  XSetErrorHandler(previous);
}

/// Puts the holder of docked tools away while their tab does not show.
void oa_native_x11_tools_hide(uint64_t holder) {
  Display* display = HolderDisplay();
  if (display && holder) {
    XUnmapWindow(display, (Window)holder);
    XFlush(display);
  }
}

/// Gives the tools back to the root window, as a window of their own, before their holder goes.
void oa_native_x11_tools_undock(uint64_t tools, uint64_t holder) {
  Display* display = HolderDisplay();
  if (!display || !tools) {
    return;
  }
  int (*previous)(Display*, XErrorEvent*) = XSetErrorHandler(IgnoreErrors);
  int x = 0;
  int y = 0;
  Window child = 0;
  XTranslateCoordinates(display, (Window)holder, DefaultRootWindow(display), 0, 0, &x, &y, &child);
  XReparentWindow(display, (Window)tools, DefaultRootWindow(display), x, y);
  XMapWindow(display, (Window)tools);
  XSync(display, False);
  XSetErrorHandler(previous);
}

// Settings' blurred background: the compositor blurs what lies behind the browser window, where it offers that
// (KWin's `_KDE_NET_WM_BLUR_BEHIND_REGION`, an empty region being the whole window; on GNOME the Blur my Shell
// extension's application blur, which an older release lets a window ask for with `_MUTTER_HINTS`).

/// Whether a compositing manager runs on the default screen.
int oa_native_x11_compositing(void) {
  Display* display = HolderDisplay();
  if (!display) {
    return 0;
  }
  char selection[32];
  snprintf(selection, sizeof selection, "_NET_WM_CM_S%d", DefaultScreen(display));
  return XGetSelectionOwner(display, XInternAtom(display, selection, False)) != None;
}

/// The running window manager's name in UTF-8 (`_NET_WM_NAME` of its `_NET_SUPPORTING_WM_CHECK` window: "KWin",
/// "GNOME Shell"), at most `capacity` bytes; its length, 0 without one.
int oa_native_x11_window_manager_name(char* name, int capacity) {
  Display* display = HolderDisplay();
  if (!display || capacity <= 0) {
    return 0;
  }
  Atom type = None;
  int format = 0;
  unsigned long items = 0;
  unsigned long after = 0;
  unsigned char* data = NULL;
  Window check = None;
  if (XGetWindowProperty(display, DefaultRootWindow(display), XInternAtom(display, "_NET_SUPPORTING_WM_CHECK", False),
                         0, 1, False, XA_WINDOW, &type, &format, &items, &after, &data) == Success &&
      data) {
    if (format == 32 && items == 1) {
      check = (Window)((unsigned long*)data)[0];
    }
    XFree(data);
  }
  if (check == None) {
    return 0;
  }
  int length = 0;
  int (*previous)(Display*, XErrorEvent*) = XSetErrorHandler(IgnoreErrors);
  data = NULL;
  if (XGetWindowProperty(display, check, XInternAtom(display, "_NET_WM_NAME", False), 0, capacity / 4 + 1, False,
                         XInternAtom(display, "UTF8_STRING", False), &type, &format, &items, &after,
                         &data) == Success &&
      data) {
    length = (int)items < capacity ? (int)items : capacity;
    memcpy(name, data, (size_t)length);
    XFree(data);
  }
  XSync(display, False);
  XSetErrorHandler(previous);
  return length;
}

/// Sets `window`'s `_MUTTER_HINTS` to `hints` (UTF-8), or removes it with `NULL`.
void oa_native_x11_set_mutter_hints(uint64_t window, const char* hints) {
  Display* display = HolderDisplay();
  if (!display || !window) {
    return;
  }
  Atom property = XInternAtom(display, "_MUTTER_HINTS", False);
  int (*previous)(Display*, XErrorEvent*) = XSetErrorHandler(IgnoreErrors);
  if (hints) {
    XChangeProperty(display, (Window)window, property, XInternAtom(display, "UTF8_STRING", False), 8,
                    PropModeReplace, (const unsigned char*)hints, (int)strlen(hints));
  } else {
    XDeleteProperty(display, (Window)window, property);
  }
  XSync(display, False);
  XSetErrorHandler(previous);
}

/// Whether a compositing manager runs on the default screen and announces KWin's blur on the root window, as
/// `KWindowEffects::isEffectAvailable` asks.
int oa_native_x11_blur_available(void) {
  Display* display = HolderDisplay();
  if (!display || !oa_native_x11_compositing()) {
    return 0;
  }
  Atom blur = XInternAtom(display, "_KDE_NET_WM_BLUR_BEHIND_REGION", True);
  if (blur == None) {
    return 0;
  }
  int count = 0;
  Atom* properties = XListProperties(display, DefaultRootWindow(display), &count);
  int found = 0;
  for (int i = 0; i < count && !found; i++) {
    found = properties[i] == blur;
  }
  if (properties) {
    XFree(properties);
  }
  return found;
}

/// Asks the compositor to blur what lies behind all of `window`, or to stop.
void oa_native_x11_set_blur_behind(uint64_t window, int on) {
  Display* display = HolderDisplay();
  if (!display || !window) {
    return;
  }
  Atom blur = XInternAtom(display, "_KDE_NET_WM_BLUR_BEHIND_REGION", False);
  int (*previous)(Display*, XErrorEvent*) = XSetErrorHandler(IgnoreErrors);
  if (on) {
    XChangeProperty(display, (Window)window, blur, XA_CARDINAL, 32, PropModeReplace, NULL, 0);
  } else {
    XDeleteProperty(display, (Window)window, blur);
  }
  XSync(display, False);
  XSetErrorHandler(previous);
}

// Picture in Picture's controls (Linux): a window of the shell kept over the engine's video window.

static int RootGeometry(Display* display, Window window, int* geometry) {
  XWindowAttributes attributes;
  if (!XGetWindowAttributes(display, window, &attributes)) {
    return 0;
  }
  Window child;
  int x = 0, y = 0;
  XTranslateCoordinates(display, window, attributes.root, 0, 0, &x, &y, &child);
  geometry[0] = x;
  geometry[1] = y;
  geometry[2] = attributes.width;
  geometry[3] = attributes.height;
  return attributes.map_state == IsViewable ? 1 : 2;
}

// A reparenting window manager places the client inside a frame. Translate the client's origin, not the frame's.
int oa_native_x11_client_origin(uint64_t owner, int* x, int* y) {
  Display* display = HolderDisplay();
  if (!display || !owner) {
    return 0;
  }
  Window child;
  XErrorHandler previous = XSetErrorHandler(IgnoreErrors);
  int translated = XTranslateCoordinates(display, (Window)owner, DefaultRootWindow(display), 0, 0, x, y, &child);
  XSetErrorHandler(previous);
  return translated;
}

/// Puts `overlay` where `target` is on the screen, the same size, and over it: 1 while the target shows, 2 while it
/// exists unshown (the overlay is unmapped), 0 once it is gone. `geometry` gets the target's root x, y, width and
/// height in pixels.
int oa_native_x11_follow(uint64_t overlay, uint64_t target, int* geometry) {
  Display* display = HolderDisplay();
  if (!display) {
    return 0;
  }
  XErrorHandler previous = XSetErrorHandler(IgnoreErrors);
  int result = RootGeometry(display, (Window)target, geometry);
  if (result == 1) {
    int current[4] = {0, 0, 0, 0};
    int shown = RootGeometry(display, (Window)overlay, current);
    if (shown != 1 || memcmp(current, geometry, sizeof current) != 0) {
      XMoveResizeWindow(display, (Window)overlay, geometry[0], geometry[1], (unsigned)geometry[2],
                        (unsigned)geometry[3]);
      XMapRaised(display, (Window)overlay);
    }
  } else if (result == 2) {
    XUnmapWindow(display, (Window)overlay);
  }
  XSync(display, False);
  XSetErrorHandler(previous);
  return result;
}

// The window manager owns the stacking order and advertises the EWMH states it accepts.
int oa_native_x11_supports_above(void) {
  Display* display = HolderDisplay();
  if (!display) {
    return 0;
  }
  Atom above = XInternAtom(display, "_NET_WM_STATE_ABOVE", False);
  Atom type = None;
  int format = 0;
  unsigned long items = 0, after = 0;
  unsigned char* data = NULL;
  int supported = 0;
  if (XGetWindowProperty(display, DefaultRootWindow(display), XInternAtom(display, "_NET_SUPPORTED", False),
                         0, 4096, False, XA_ATOM, &type, &format, &items, &after, &data) == Success &&
      type == XA_ATOM && format == 32 && data) {
    for (unsigned long i = 0; i < items; ++i) {
      if (((Atom*)data)[i] == above) {
        supported = 1;
        break;
      }
    }
  }
  if (data) {
    XFree(data);
  }
  return supported;
}

void oa_native_x11_toggle_above(uint64_t window) {
  Display* display = HolderDisplay();
  if (!display || !window) {
    return;
  }
  XEvent event = {0};
  event.xclient.type = ClientMessage;
  event.xclient.window = (Window)window;
  event.xclient.message_type = XInternAtom(display, "_NET_WM_STATE", False);
  event.xclient.format = 32;
  event.xclient.data.l[0] = 2;  // _NET_WM_STATE_TOGGLE
  event.xclient.data.l[1] = XInternAtom(display, "_NET_WM_STATE_ABOVE", False);
  event.xclient.data.l[3] = 1;  // requested by the application
  XSendEvent(display, DefaultRootWindow(display), False, SubstructureRedirectMask | SubstructureNotifyMask, &event);
  XFlush(display);
}

void oa_native_x11_set_visible(uint64_t window, int visible) {
  Display* display = HolderDisplay();
  if (!display) {
    return;
  }
  XErrorHandler previous = XSetErrorHandler(IgnoreErrors);
  if (visible) {
    XMapRaised(display, (Window)window);
  } else {
    XUnmapWindow(display, (Window)window);
  }
  XSync(display, False);
  XSetErrorHandler(previous);
}

/// The pointer's place on the screen, in pixels.
int oa_native_x11_pointer(int* x, int* y) {
  Display* display = HolderDisplay();
  if (!display) {
    return 0;
  }
  Window root, child;
  int window_x, window_y;
  unsigned mask;
  return XQueryPointer(display, DefaultRootWindow(display), &root, &child, x, y, &window_x, &window_y, &mask);
}

/// Gives `window` an empty input shape: the pointer goes to whatever lies under it, as under a tooltip.
void oa_native_x11_pass_pointer(uint64_t window) {
  Display* display = HolderDisplay();
  if (!display) {
    return;
  }
  XErrorHandler previous = XSetErrorHandler(IgnoreErrors);
  XShapeCombineRectangles(display, (Window)window, ShapeInput, 0, 0, NULL, 0, ShapeSet, Unsorted);
  XSync(display, False);
  XSetErrorHandler(previous);
}

/// Limits what `window` shows to `count` rectangles (x, y, width, height in pixels), or shows all of it again with a
/// negative count. Only the bounding shape: where no compositing manager draws a clear window as such.
void oa_native_x11_clip(uint64_t window, const int* rects, int count) {
  Display* display = HolderDisplay();
  if (!display) {
    return;
  }
  XErrorHandler previous = XSetErrorHandler(IgnoreErrors);
  if (count < 0) {
    XShapeCombineMask(display, (Window)window, ShapeBounding, 0, 0, None, ShapeSet);
  } else {
    XRectangle* shapes = count > 0 ? calloc((size_t)count, sizeof(XRectangle)) : NULL;
    for (int i = 0; i < count; i++) {
      shapes[i].x = (short)rects[i * 4];
      shapes[i].y = (short)rects[i * 4 + 1];
      shapes[i].width = (unsigned short)(rects[i * 4 + 2] > 0 ? rects[i * 4 + 2] : 0);
      shapes[i].height = (unsigned short)(rects[i * 4 + 3] > 0 ? rects[i * 4 + 3] : 0);
    }
    XShapeCombineRectangles(display, (Window)window, ShapeBounding, 0, 0, shapes, count, ShapeSet, Unsorted);
    free(shapes);
  }
  XSync(display, False);
  XSetErrorHandler(previous);
}
