// The X11 window a page sits in inside a GPUI window on Linux. GPUI's window has a 32-bit ARGB visual, and
// an engine makes its page window with the screen's default visual, which X refuses as a direct child of a
// window of another depth; this holder has the default visual, its own colormap and a border pixel, which X
// allows, and the engine's window goes inside it.

#include <X11/Xlib.h>
#include <X11/Xutil.h>
#include <stdint.h>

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

/// Places the holder in its parent in device pixels; an empty size takes it off the screen.
void oa_native_x11_holder_place(uint64_t holder, int x, int y, int width, int height) {
  Display* display = HolderDisplay();
  if (!display || !holder) {
    return;
  }
  if (width <= 0 || height <= 0) {
    XUnmapWindow(display, (Window)holder);
  } else {
    XMoveResizeWindow(display, (Window)holder, x, y, (unsigned)width, (unsigned)height);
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
