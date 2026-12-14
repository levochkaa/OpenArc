#import <Cocoa/Cocoa.h>
#import <objc/runtime.h>
#include <assert.h>


typedef NSEvent* (^Handler)(NSEvent*);
static NSMutableArray<Handler>* handlers;
// Intercept registration only in this executable. No application or visible windows are required.
static id RecordMonitor(id owner, SEL selector, NSEventMask mask, Handler handler) {
  assert(mask == NSEventMaskKeyDown);
  [handlers addObject:[handler copy]];
  return handler;
}

@interface StubWindow : NSObject
@property(nonatomic, strong) NSView* firstResponder;
@end
@implementation StubWindow
@end

@interface StubEvent : NSObject
@property(nonatomic, strong) StubWindow* window;
@property(nonatomic) unsigned short keyCode;
@property(nonatomic) BOOL isARepeat;
@property(nonatomic) NSEventModifierFlags modifierFlags;
@end
@implementation StubEvent
@end

static int releases;
static void Release(void* token) {
  assert(token);
  ++releases;
}
static BOOL lastSame;
static int calls;
static bool ReceiveEscape(void* token, bool same) {
  ++calls;
  lastSame = same;
  return same;
}

void oa_native_watch_page_escape(void*, bool (*)(void*, bool), void*, void (*)(void*));

int main(void) {
  @autoreleasepool {
    handlers = [NSMutableArray array];
    Method registration = class_getClassMethod(NSEvent.class, @selector(addLocalMonitorForEventsMatchingMask:handler:));
    assert(registration);
    method_setImplementation(registration, (IMP)RecordMonitor);
    for (int i = 0; i < 50; ++i) {
      @autoreleasepool {
        StubEvent* event = [StubEvent new];
        event.window = [StubWindow new];
        event.window.firstResponder = [NSView new];
        event.keyCode = 53;
        oa_native_watch_page_escape((__bridge void*)event, ReceiveEscape, &calls, Release);
        [NSNotificationCenter.defaultCenter postNotificationName:NSWindowWillCloseNotification object:event.window];
      }
    }
    assert(handlers.count == 1 && releases == 50);
    Handler dispatch = handlers.firstObject;
    StubEvent* event = [StubEvent new];
    event.keyCode = 53;
    NSEvent* key = (NSEvent*)event;
    oa_native_watch_page_escape((__bridge void*)event, ReceiveEscape, &calls, Release);
    assert(releases == 51);
    event.window = [StubWindow new];
    assert(dispatch(key) == key && calls == 0);
    event.window.firstResponder = [NSView new];
    oa_native_watch_page_escape((__bridge void*)event, ReceiveEscape, &calls, Release);
    assert(dispatch(key) == key && !lastSame);
    assert(dispatch(key) == nil && lastSame);
    NSView* page = event.window.firstResponder;
    event.window.firstResponder = [NSView new];
    assert(dispatch(key) == key && !lastSame);
    event.window.firstResponder = nil;
    assert(dispatch(key) == key && calls == 3);
    event.window.firstResponder = page;
    event.isARepeat = YES;
    assert(dispatch(key) == key && calls == 3);
    event.isARepeat = NO;
    event.modifierFlags = NSEventModifierFlagCommand;
    assert(dispatch(key) == key && calls == 3);
    event.modifierFlags = 0;
    assert(dispatch(key) == key && !lastSame && calls == 4);
    [NSNotificationCenter.defaultCenter postNotificationName:NSWindowWillCloseNotification object:event.window];
    assert(dispatch(key) == key && calls == 4 && releases == 52);
  }
  return 0;
}
