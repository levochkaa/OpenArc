// Copyright 2025 The Chromium Authors
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#ifndef CHROME_BROWSER_UI_VIEWS_OVERLAY_VIDEO_OVERLAY_WINDOW_NATIVE_WIDGET_MAC_H_
#define CHROME_BROWSER_UI_VIEWS_OVERLAY_VIDEO_OVERLAY_WINDOW_NATIVE_WIDGET_MAC_H_

#include <memory>
#include <string>

#include "base/functional/callback.h"
#include "ui/gfx/geometry/size.h"
#include "ui/gfx/image/image_skia.h"
#include "ui/views/widget/native_widget_mac.h"

class VideoOverlayWindowViews;

// OpenArc: what the window plays, for the controls the app draws over it.
struct OpenArcPictureInPictureState {
  bool visible = false;
  bool closed = false;
  bool playing = false;
  bool ended = false;
  bool play_pause = false;
  bool playback_controls = true;
  bool live = false;
  bool muted = false;
  bool mute_control = false;
  bool previous_track = false;
  bool next_track = false;
  bool skip_ad = false;
  bool microphone = false;
  bool microphone_muted = false;
  bool camera = false;
  bool camera_on = false;
  bool hang_up = false;
  // The origin stays on screen until the user has used the window.
  bool title_required = false;
  // Chromium's own prompt (automatic Picture in Picture) takes the clicks.
  bool prompt_shown = false;
  double position = 0;
  double duration = 0;
  double rate = 0;
  // From 0 to 1, or negative while unknown.
  double volume = -1;
  std::u16string source_title;
  gfx::ImageSkia favicon;
  gfx::Size natural_size;
};

// This NativeWidget allows VideoOverlayWindowViews to have default Mac window
// styling despite removing the standard frame.
class VideoOverlayWindowNativeWidgetMac : public views::NativeWidgetMac {
 public:
  // OpenArc: a command from the app's controls, with its number when it has
  // one (a seek, a volume).
  using OpenArcCommandCallback =
      base::RepeatingCallback<void(const std::string& command, double value)>;

  VideoOverlayWindowNativeWidgetMac(VideoOverlayWindowViews* widget);
  VideoOverlayWindowNativeWidgetMac(const VideoOverlayWindowNativeWidgetMac&) =
      delete;
  VideoOverlayWindowNativeWidgetMac& operator=(
      const VideoOverlayWindowNativeWidgetMac&) = delete;

  ~VideoOverlayWindowNativeWidgetMac() override;

  // OpenArc: the app draws the window's controls. It finds the window through
  // the state notification and answers with commands on the same window.
  void StartOpenArcControls(OpenArcCommandCallback callback);
  void PostOpenArcState(const OpenArcPictureInPictureState& state);

 protected:
  // NativeWidgetMac:
  void PopulateCreateWindowParams(
      const views::Widget::InitParams& widget_params,
      remote_cocoa::mojom::CreateWindowParams* params) override;

 private:
  struct OpenArcControls;
  std::unique_ptr<OpenArcControls> openarc_controls_;
};

#endif  // CHROME_BROWSER_UI_VIEWS_OVERLAY_VIDEO_OVERLAY_WINDOW_NATIVE_WIDGET_MAC_H_
