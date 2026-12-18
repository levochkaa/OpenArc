// Updates for the shell. Sparkle and the AppKit interface's update policy live in the Mac app the shell runs in, whose
// `OpenArcUpdates` class (`Sources/Browser/GPUIShell/BrowserGPUIUpdates.swift`) runs them; the shell draws the toast
// it reports. Everything here runs on the main thread.

#import <Foundation/Foundation.h>

#include <stdbool.h>

@protocol OpenArcUpdatesBridge
+ (void)startWithChanged:(void (^)(NSString* _Nullable title, NSString* _Nullable action))changed;
+ (void)performToastAction;
+ (void)checkForUpdates;
+ (BOOL)isInstallingUpdate;
+ (BOOL)automaticUpdatesEnabled;
+ (void)setAutomaticUpdatesEnabled:(BOOL)enabled;
@optional
+ (BOOL)bundleReplaced;
+ (void)setMediaActive:(BOOL)active;
+ (void)setDownloading:(BOOL)downloading;
@end

static Class<OpenArcUpdatesBridge> OpenArcUpdatesClass(void) {
  Class bridge = NSClassFromString(@"OpenArcUpdates");
  return [bridge respondsToSelector:@selector(startWithChanged:)] ? (Class<OpenArcUpdatesBridge>)bridge : nil;
}

typedef void (*OpenArcUpdatesChanged)(void* context, const char* title, const char* action);

/// Starts the updater; `changed` gets the toast's title and action title, or NULLs, now and each time it changes.
/// False when the app has no bridge (a shell outside the Mac app).
bool oa_updates_start(OpenArcUpdatesChanged changed, void* context) {
  Class<OpenArcUpdatesBridge> bridge = OpenArcUpdatesClass();
  if (!bridge) {
    return false;
  }
  [bridge startWithChanged:^(NSString* title, NSString* action) {
    changed(context, title.UTF8String, action.UTF8String);
  }];
  return true;
}

void oa_updates_perform_toast_action(void) {
  [OpenArcUpdatesClass() performToastAction];
}

void oa_updates_check(void) {
  [OpenArcUpdatesClass() checkForUpdates];
}

bool oa_updates_installing(void) {
  return [OpenArcUpdatesClass() isInstallingUpdate];
}

/// Whether the app's bundle was replaced on disk while it runs, so no new page process starts until a relaunch.
bool oa_updates_bundle_replaced(void) {
  Class<OpenArcUpdatesBridge> bridge = OpenArcUpdatesClass();
  return [(Class)bridge respondsToSelector:@selector(bundleReplaced)] && [bridge bundleReplaced];
}

void oa_updates_set_automatic(bool enabled) {
  [OpenArcUpdatesClass() setAutomaticUpdatesEnabled:enabled];
}

/// Whether a tab of the shell plays media or records: a downloaded update waits for it before installing while the
/// computer is idle.
void oa_updates_set_media_active(bool active) {
  Class<OpenArcUpdatesBridge> bridge = OpenArcUpdatesClass();
  if ([(Class)bridge respondsToSelector:@selector(setMediaActive:)]) {
    [bridge setMediaActive:active];
  }
}

/// Whether a download of the shell is under way: the update waits for it too.
void oa_updates_set_downloading(bool downloading) {
  Class<OpenArcUpdatesBridge> bridge = OpenArcUpdatesClass();
  if ([(Class)bridge respondsToSelector:@selector(setDownloading:)]) {
    [bridge setDownloading:downloading];
  }
}
