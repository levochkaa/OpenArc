// Exercise the real page holder and an engine on a second X connection.
// On a test display, build from the project root with:
// cc script/gpui_shell/test_x11_page_holder.c Desktop/openarc-native/shim/openarc_native_x11.c -lX11 -lXext -lX11-xcb -lxcb -lm
#include <X11/Xlib.h>
#include <stdint.h>
#include <stdio.h>

uint64_t oa_native_x11_holder_create(uint64_t parent);
void oa_native_x11_holder_release(uint64_t holder);
void oa_native_x11_holder_destroy(uint64_t holder);

static int errors;

static int RecordError(Display* display, XErrorEvent* event) {
  if (++errors == 1) {
    char message[256];
    XGetErrorText(display, event->error_code, message, sizeof(message));
    fprintf(stderr, "X11 request %d: %s\n", event->request_code, message);
  }
  return 0;
}

int main(void) {
  Display* engine = XOpenDisplay(NULL);
  if (!engine) {
    fprintf(stderr, "An X11 test display is required\n");
    return 2;
  }
  XSetErrorHandler(RecordError);
  // Request the child immediately, before any other round trip can hide a race.
  const int trials = 1400;
  for (int i = 0; i < trials; ++i) {
    Window holder = oa_native_x11_holder_create(DefaultRootWindow(engine));
    XCreateSimpleWindow(engine, holder, 0, 0, 8, 8, 0, 0, 0);
    XSync(engine, False);
    XDestroyWindow(engine, holder);
  }
  // Both close orders occur in practice. When the GPUI parent closes first,
  // late cleanup must not invalidate the Xlib connection. Otherwise the engine
  // must still be able to use its window after the GPUI parent has gone.
  for (int parent_first = 0; parent_first < 2; ++parent_first) {
    Window parent = XCreateSimpleWindow(engine, DefaultRootWindow(engine), 0, 0, 16, 16, 0, 0, 0);
    XSync(engine, False);
    Window holder = oa_native_x11_holder_create(parent);
    Window child = XCreateSimpleWindow(engine, holder, 0, 0, 8, 8, 0, 0, 0);
    XSync(engine, False);
    if (parent_first) {
      XDestroyWindow(engine, parent);
      XSync(engine, False);
      oa_native_x11_holder_release(holder);
    } else {
      oa_native_x11_holder_release(holder);
      XDestroyWindow(engine, parent);
      XMoveWindow(engine, child, 1, 1);
      XDestroyWindow(engine, child);
      XSync(engine, False);
    }
    oa_native_x11_holder_destroy(holder);
    // Creating the next holder flushes and waits for all requests on the shim connection.
    Window another = oa_native_x11_holder_create(DefaultRootWindow(engine));
    oa_native_x11_holder_destroy(another);
  }
  XSync(engine, False);
  XCloseDisplay(engine);
  printf("%d X11 errors in %d page creations\n", errors, trials);
  return errors != 0;
}
