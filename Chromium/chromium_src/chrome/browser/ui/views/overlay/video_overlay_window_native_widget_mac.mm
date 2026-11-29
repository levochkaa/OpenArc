// Copyright 2025 The Chromium Authors
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#include "chrome/browser/ui/views/overlay/video_overlay_window_native_widget_mac.h"

#import <Cocoa/Cocoa.h>

#include "base/strings/sys_string_conversions.h"
#include "chrome/browser/ui/views/overlay/video_overlay_window_views.h"
#include "components/remote_cocoa/common/native_widget_ns_window.mojom.h"
#include "ui/gfx/image/image.h"

// OpenArc: the app's controls and this window talk through two notifications
// on the window's NSWindow. The app's side is
// Sources/Browser/NativeUI/BrowserPictureInPictureWindow.swift.
namespace {

NSString* const kOpenArcStateNotification =
    @"OpenArcPictureInPictureStateDidChange";
NSString* const kOpenArcCommandNotification =
    @"OpenArcPictureInPictureCommand";

}  // namespace

struct VideoOverlayWindowNativeWidgetMac::OpenArcControls {
  ~OpenArcControls() {
    if (observer) {
      [NSNotificationCenter.defaultCenter removeObserver:observer];
    }
  }

  id observer = nil;
};

VideoOverlayWindowNativeWidgetMac::VideoOverlayWindowNativeWidgetMac(
    VideoOverlayWindowViews* widget)
    : NativeWidgetMac(widget) {}

VideoOverlayWindowNativeWidgetMac::~VideoOverlayWindowNativeWidgetMac() =
    default;

void VideoOverlayWindowNativeWidgetMac::PopulateCreateWindowParams(
    const views::Widget::InitParams& widget_params,
    remote_cocoa::mojom::CreateWindowParams* params) {
  params->window_class = remote_cocoa::mojom::WindowClass::kFrameless;
  params->style_mask = NSWindowStyleMaskFullSizeContentView;
}

void VideoOverlayWindowNativeWidgetMac::StartOpenArcControls(
    OpenArcCommandCallback callback) {
  NSWindow* window = GetNativeWindow().GetNativeNSWindow();
  if (!window || openarc_controls_) {
    return;
  }
  openarc_controls_ = std::make_unique<OpenArcControls>();
  openarc_controls_->observer = [NSNotificationCenter.defaultCenter
      addObserverForName:kOpenArcCommandNotification
                  object:window
                   queue:nil
              usingBlock:^(NSNotification* notification) {
                NSString* command = notification.userInfo[@"command"];
                NSNumber* value = notification.userInfo[@"value"];
                if (![command isKindOfClass:NSString.class]) {
                  return;
                }
                callback.Run(base::SysNSStringToUTF8(command),
                             [value isKindOfClass:NSNumber.class]
                                 ? value.doubleValue
                                 : 0);
              }];
}

void VideoOverlayWindowNativeWidgetMac::PostOpenArcState(
    const OpenArcPictureInPictureState& state) {
  NSWindow* window = GetNativeWindow().GetNativeNSWindow();
  if (!window) {
    return;
  }
  NSMutableDictionary* info = [@{
    @"visible" : @(state.visible),
    @"closed" : @(state.closed),
    @"playing" : @(state.playing),
    @"ended" : @(state.ended),
    @"playPause" : @(state.play_pause),
    @"playbackControls" : @(state.playback_controls),
    @"live" : @(state.live),
    @"muted" : @(state.muted),
    @"muteControl" : @(state.mute_control),
    @"previousTrack" : @(state.previous_track),
    @"nextTrack" : @(state.next_track),
    @"skipAd" : @(state.skip_ad),
    @"microphone" : @(state.microphone),
    @"microphoneMuted" : @(state.microphone_muted),
    @"camera" : @(state.camera),
    @"cameraOn" : @(state.camera_on),
    @"hangUp" : @(state.hang_up),
    @"titleRequired" : @(state.title_required),
    @"promptShown" : @(state.prompt_shown),
    @"position" : @(state.position),
    @"duration" : @(state.duration),
    @"rate" : @(state.rate),
    @"volume" : @(state.volume),
    @"positionDate" : NSDate.date,
    @"sourceTitle" : base::SysUTF16ToNSString(state.source_title),
    @"naturalSize" : [NSValue
        valueWithSize:NSMakeSize(state.natural_size.width(),
                                 state.natural_size.height())],
  } mutableCopy];
  if (!state.favicon.isNull()) {
    NSImage* favicon = gfx::Image(state.favicon).ToNSImage();
    if (favicon) {
      info[@"favicon"] = favicon;
    }
  }
  [NSNotificationCenter.defaultCenter
      postNotificationName:kOpenArcStateNotification
                    object:window
                  userInfo:info];
}
