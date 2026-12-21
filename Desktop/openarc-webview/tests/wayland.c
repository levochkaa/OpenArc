// Run on an isolated Wayland compositor with no XWayland:
// cc tests/wayland.c $(pkg-config --cflags webkit2gtk-4.1) -lX11 -ldl -o /tmp/wv-test
// env -u DISPLAY /tmp/wv-test
#include "../shim/openarc_webview_gtk.c"
#include <assert.h>

static void wait_for_page(oa_page_id id, int width, int height, const char* title) {
  gint64 deadline = F(g_get_monotonic_time)() + 8000000;
  while (F(g_get_monotonic_time)() < deadline) {
    F(g_main_context_iteration)(NULL, FALSE);
    const char* actual = F(webkit_web_view_get_title)(FindPage(id)->view);
    if (actual && !strcmp(title, actual)) {
      if (!width) return;
      int w, h;
      const uint8_t* frame = oa_wv_page_frame(id, &w, &h);
      if (frame && w == width && h == height && !memcmp(frame + (h / 2 * w + w / 2) * 4, "\x73\xb3\xff\xff", 4)) {
        assert(!oa_wv_page_frame(id, &w, &h));
        return;
      }
    }
    usleep(1000);
  }
  fprintf(stderr, "Timed out waiting for %dx%d page with title %s\n", width, height, title);
  exit(1);
}

static int copies;
static void copied(const char* text) {
  ++copies;
  assert(!strcmp(text, "aПроба"));
}

static void shortcut(oa_page_id id, int code) {
  oa_wv_page_input(id, 5, 0, 0, 0, 0, 0, 0, 2, code, "");
  oa_wv_page_input(id, 6, 0, 0, 0, 0, 0, 0, 2, code, "");
}

static void click_at(oa_page_id id, int x) {
  for (int kind = 0; kind <= 2; ++kind)
    oa_wv_page_input(id, kind, x, 52, 0, 0, kind ? 1 : 0, 1, 0, 0, "");
}

int main(void) {
  assert(!getenv("DISPLAY") && getenv("WAYLAND_DISPLAY"));
  const char* url = "data:text/html;charset=utf-8,<title>Ready</title><body style='background:rgb(255,179,115)'>"
                    "<input onfocus='document.title=\"Focused\"' style='width:180px;height:44px' oninput='document.title=this.value'>"
                    "<button style='width:88px;height:44px' onclick='document.title+=\"!\"'>Click</button>";
  oa_page_id id = oa_wv_page_create(0, url, false, NULL);
  assert(id);
  oa_wv_page_set_device_scale(id, 2);
  oa_wv_page_set_bounds(id, 0, 0, 1280, 960);
  wait_for_page(id, 1280, 960, "Ready");
  click_at(id, 100);
  wait_for_page(id, 0, 0, "Focused");
  oa_wv_page_input(id, 5, 0, 0, 0, 0, 0, 0, 0, 65, "a");
  oa_wv_page_input(id, 6, 0, 0, 0, 0, 0, 0, 0, 65, "");
  wait_for_page(id, 0, 0, "a");
  oa_wv_page_input(id, 7, 0, 0, 0, 0, 0, 0, 0, 0, "Проба");
  wait_for_page(id, 0, 0, "aПроба");
  oa_wv_set_clipboard_sink(copied);
  shortcut(id, 'A');
  shortcut(id, 'C');
  gint64 deadline = F(g_get_monotonic_time)() + 3000000;
  while (!copies && F(g_get_monotonic_time)() < deadline) {
    F(g_main_context_iteration)(NULL, FALSE);
    usleep(1000);
  }
  assert(copies == 1);
  oa_wv_page_input(id, 8, 0, 0, 0, 0, 0, 0, 0, 0, "From GPUI");
  shortcut(id, 'V');
  wait_for_page(id, 0, 0, "From GPUI");
  click_at(id, 460);
  wait_for_page(id, 0, 0, "From GPUI!");
  oa_wv_page_set_hidden(id, true);
  int w, h;
  assert(!oa_wv_page_frame(id, &w, &h));
  oa_wv_page_set_bounds(id, 0, 0, 640, 480);
  oa_wv_page_set_device_scale(id, 1);
  oa_wv_page_set_hidden(id, false);
  wait_for_page(id, 640, 480, "From GPUI!");
  assert(oa_wv_page_zoom(id) == 1 && copies == 1);
  oa_wv_page_close(id);
  assert(!oa_wv_page_frame(id, &w, &h));
  puts("WebKitGTK Wayland frame and input OK");
}
