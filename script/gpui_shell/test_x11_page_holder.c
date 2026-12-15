// Exercise the real page holder and an engine on a second X connection.
// On a test display, build from the project root with:
// cc script/gpui_shell/test_x11_page_holder.c Desktop/openarc-native/shim/openarc_native_x11.c -lX11 -lXext -lm
#include <X11/Xlib.h>
#include <stdint.h>
#include <stdio.h>

uint64_t oa_native_x11_holder_create(uint64_t parent);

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
  XSync(engine, False);
  XCloseDisplay(engine);
  printf("%d X11 errors in %d page creations\n", errors, trials);
  return errors != 0;
}
