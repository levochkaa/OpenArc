// The X11 window a page sits in inside a GPUI window on Linux. GPUI's window has a 32-bit ARGB visual, and
// an engine makes its page window with the screen's default visual, which X refuses as a direct child of a
// window of another depth; this holder has the default visual, its own colormap and a border pixel, which X
// allows, and the engine's window goes inside it.

#include <X11/Xlib.h>
#include <X11/Xutil.h>
#include <X11/extensions/shape.h>
#include <math.h>
#include <stdint.h>
#include <stdlib.h>

static Display* g_display;

static Display* HolderDisplay(void) {
  if (!g_display) {
    XInitThreads();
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
  attributes.colormap = XCreateColormap(display, (Window)parent, DefaultVisual(display, screen), AllocNone);
  attributes.border_pixel = 0;
  attributes.background_pixel = WhitePixel(display, screen);
  const Window holder =
      XCreateWindow(display, (Window)parent, 0, 0, 1, 1, 0, DefaultDepth(display, screen), InputOutput,
                    DefaultVisual(display, screen), CWColormap | CWBorderPixel | CWBackPixel, &attributes);
  XFlush(display);
  return (uint64_t)holder;
}

/// Gives the holder, and so the page inside, rounded corners of `radius` device pixels: one rectangle per row of
/// the corner arcs and one for the middle.
static void RoundCorners(Display* display, Window holder, int width, int height, int radius) {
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
    const XRectangle top = {(short)inset, (short)row, (unsigned short)(width - inset * 2), 1};
    const XRectangle bottom = {(short)inset, (short)(height - 1 - row), (unsigned short)(width - inset * 2), 1};
    rows[count++] = top;
    rows[count++] = bottom;
  }
  const XRectangle middle = {0, (short)radius, (unsigned short)width, (unsigned short)(height - radius * 2)};
  rows[count++] = middle;
  XShapeCombineRectangles(display, holder, ShapeBounding, 0, 0, rows, count, ShapeSet, Unsorted);
  free(rows);
}

/// Places the holder in its parent in device pixels, with corners rounded by `radius` device pixels and `count`
/// rectangles (x, y, width, height in device pixels from the holder's top left, four ints each) cut out of it, where
/// the window draws over the page; an empty size takes it off the screen.
void oa_native_x11_holder_place(uint64_t holder, int x, int y, int width, int height, int radius, const int* holes,
                                int count) {
  Display* display = HolderDisplay();
  if (!display || !holder) {
    return;
  }
  if (width <= 0 || height <= 0) {
    XUnmapWindow(display, (Window)holder);
  } else {
    XMoveResizeWindow(display, (Window)holder, x, y, (unsigned)width, (unsigned)height);
    RoundCorners(display, (Window)holder, width, height, radius);
    if (holes && count > 0) {
      XRectangle* cut = calloc((size_t)count, sizeof(XRectangle));
      if (cut) {
        for (int index = 0; index < count; index++) {
          const int* hole = holes + index * 4;
          const XRectangle rectangle = {(short)hole[0], (short)hole[1], (unsigned short)hole[2],
                                        (unsigned short)hole[3]};
          cut[index] = rectangle;
        }
        XShapeCombineRectangles(display, (Window)holder, ShapeBounding, 0, 0, cut, count, ShapeSubtract, Unsorted);
        free(cut);
      }
    }
    XMapWindow(display, (Window)holder);
  }
  XFlush(display);
}

/// Moves the holder out of its parent, to the root window and off the screen, so destroying the parent
/// leaves the page's window inside it alive for its engine to close.
void oa_native_x11_holder_release(uint64_t holder) {
  Display* display = HolderDisplay();
  if (display && holder) {
    XUnmapWindow(display, (Window)holder);
    XReparentWindow(display, (Window)holder, DefaultRootWindow(display), 0, 0);
    // Done before GPUI's own connection destroys the parent.
    XSync(display, False);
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
    XDestroyWindow(display, (Window)holder);
    XFlush(display);
  }
}

/// Whether a Control key is down now, as the X server's modifier state says: 1 down, 0 up, -1 without a display.
int oa_native_x11_control_down(void) {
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
  return (mask & ControlMask) ? 1 : 0;
}
