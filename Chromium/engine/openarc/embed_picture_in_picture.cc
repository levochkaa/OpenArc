// Picture in Picture on Windows and Linux; see embed_picture_in_picture.h.

#include "openarc/embed_picture_in_picture.h"

#include <stddef.h>

#include <map>
#include <string>
#include <utility>

#include "base/compiler_specific.h"
#include "base/no_destructor.h"
#include "base/strings/utf_string_conversions.h"
#include "chrome/browser/openarc_engine_hooks.h"
#include "openarc/embed_notifications.h"
#include "ui/aura/window.h"
#include "ui/aura/window_tree_host.h"
#include "ui/display/screen.h"
#include "ui/gfx/geometry/rect.h"
#include "ui/gfx/geometry/rect_conversions.h"
#include "ui/gfx/geometry/rect_f.h"
#include "ui/views/widget/widget.h"

namespace openarc::embed {

namespace {

struct Window {
  views::Widget* widget = nullptr;
  openarc::PictureInPictureCommand command;
};

// The windows with the shell's controls, by the number the shell knows them by.
std::map<uint64_t, Window>& Windows() {
  static base::NoDestructor<std::map<uint64_t, Window>> windows;
  return *windows;
}

uint64_t NumberOf(views::Widget* widget) {
  for (const auto& [number, window] : Windows()) {
    if (window.widget == widget) {
      return number;
    }
  }
  return 0;
}

// The shell's member, or null where its table (an older shell's) ends before it.
auto StateEvent() {
  const oa_chrome_more_events& events = MoreEvents();
  constexpr size_t end = offsetof(oa_chrome_more_events, picture_in_picture_state) +
                         sizeof(oa_chrome_more_events::picture_in_picture_state);
  return events.size >= end ? events.picture_in_picture_state : nullptr;
}

// The shell's function lives in its library, outside Chrome, so control-flow integrity's indirect-call check would
// stop the call.
DISABLE_CFI_ICALL void Report(uint64_t number, const oa_chrome_pip_state& state) {
  if (auto event = StateEvent()) {
    event(MoreEvents().context, number, &state);
  }
}

uint64_t NativeWindowOf(views::Widget* widget) {
  aura::Window* window = widget->GetNativeWindow();
  if (!window || !window->GetHost()) {
    return 0;
  }
#if BUILDFLAG(IS_WIN)
  return reinterpret_cast<uint64_t>(window->GetHost()->GetAcceleratedWidget());
#else
  return static_cast<uint64_t>(window->GetHost()->GetAcceleratedWidget());
#endif
}

bool Opened(views::Widget* widget, openarc::PictureInPictureCommand command) {
  if (!StateEvent()) {
    return false;
  }
  static uint64_t next = 0;
  Windows()[++next] = Window{widget, std::move(command)};
  return true;
}

void StateChanged(views::Widget* widget, const openarc::PictureInPictureState& state) {
  const uint64_t number = NumberOf(widget);
  if (!number) {
    return;
  }
  const std::string title = base::UTF16ToUTF8(state.source_title);
  oa_chrome_pip_state reported = {};
  reported.visible = state.visible;
  reported.closed = state.closed;
  reported.playing = state.playing;
  reported.ended = state.ended;
  reported.play_pause = state.play_pause;
  reported.playback_controls = state.playback_controls;
  reported.live = state.live;
  reported.muted = state.muted;
  reported.mute_control = state.mute_control;
  reported.previous_track = state.previous_track;
  reported.next_track = state.next_track;
  reported.skip_ad = state.skip_ad;
  reported.microphone = state.microphone;
  reported.microphone_muted = state.microphone_muted;
  reported.camera = state.camera;
  reported.camera_on = state.camera_on;
  reported.hang_up = state.hang_up;
  reported.title_required = state.title_required;
  reported.prompt_shown = state.prompt_shown;
  reported.has_volume = state.volume >= 0;
  reported.position = state.position;
  reported.duration = state.duration;
  reported.rate = state.rate;
  reported.volume = state.volume;
  reported.natural_width = state.natural_width;
  reported.natural_height = state.natural_height;
  reported.source_title = title.c_str();
  reported.native_window = state.closed ? 0 : NativeWindowOf(widget);
  if (state.closed) {
    Windows().erase(number);
  }
  Report(number, reported);
}

views::Widget* WidgetOf(uint64_t number) {
  auto found = Windows().find(number);
  return found == Windows().end() ? nullptr : found->second.widget;
}

}  // namespace

void InstallPictureInPicture() {
  openarc::g_picture_in_picture_opened = &Opened;
  openarc::g_picture_in_picture_state = &StateChanged;
}

void PictureInPictureCommand(uint64_t window, const char* command, double value) {
  auto found = Windows().find(window);
  if (found == Windows().end() || !command) {
    return;
  }
  // A copy: the command may close the window, which takes it from the list.
  openarc::PictureInPictureCommand callback = found->second.command;
  callback.Run(command, value);
}

bool PictureInPictureFrames(uint64_t window, double* frame, double* work_area) {
  views::Widget* widget = WidgetOf(window);
  if (!widget || !frame || !work_area) {
    return false;
  }
  const gfx::Rect bounds = widget->GetWindowBoundsInScreen();
  const gfx::Rect area = display::Screen::Get()->GetDisplayMatching(bounds).work_area();
  frame[0] = bounds.x();
  frame[1] = bounds.y();
  frame[2] = bounds.width();
  frame[3] = bounds.height();
  work_area[0] = area.x();
  work_area[1] = area.y();
  work_area[2] = area.width();
  work_area[3] = area.height();
  return true;
}

void SetPictureInPictureFrame(uint64_t window, double x, double y, double width, double height) {
  views::Widget* widget = WidgetOf(window);
  if (!widget || width <= 0 || height <= 0) {
    return;
  }
  widget->SetBounds(gfx::ToRoundedRect(gfx::RectF(x, y, width, height)));
}

}  // namespace openarc::embed
