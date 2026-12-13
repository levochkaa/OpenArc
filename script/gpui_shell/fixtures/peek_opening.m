// Exercise the real native layer tree without creating a window or requesting focus.
#import <Cocoa/Cocoa.h>
#import <QuartzCore/QuartzCore.h>
#include <assert.h>

extern bool oa_native_open_peek(void* view, const double (*frames)[9], size_t count, double duration);
extern void oa_native_present_peek(void* view, const double* frame);
extern void* oa_native_peek_page_fade(void* view, const double* alpha, size_t count, double duration);
extern void oa_native_end_peek_page_fade(void* handle);

static void CheckOpening(CALayer* layer, NSString* key) {
  CAKeyframeAnimation* animation = (CAKeyframeAnimation*)[layer animationForKey:key];
  assert([animation isKindOfClass:CAKeyframeAnimation.class]);
  assert(animation.values.count == 2 && animation.duration == 0.3);
  // A time set before the transaction commits consumes the strip while the panel is still invisible.
  assert(animation.beginTime == 0);
}

int main(void) {
  @autoreleasepool {
    [CATransaction begin];
    NSView* host = [[NSView alloc] initWithFrame:NSMakeRect(0, 0, 640, 480)];
    host.wantsLayer = YES;
    NSView* overlay = [[NSView alloc] initWithFrame:host.bounds];
    [host addSubview:overlay];
    CALayer* root = [CALayer layer];
    [root addSublayer:host.layer];
    const double frames[][9] = {{20, 10, 600, 460, 1.05, 120, 32, 0, 1},
                                {20, 10, 600, 460, 1, 0, 460, 12, 1}};
    assert(oa_native_open_peek((__bridge void*)overlay, frames, 2, 0.3));
    CheckOpening(host.layer, @"peek.open");
    CheckOpening(host.layer.mask, @"peek.height");
    CheckOpening(host.layer.mask, @"peek.radius");
    CheckOpening(root.sublayers.firstObject, @"peek.shadow");
    const double alpha[] = {1, 0.3};
    void* page = (__bridge void*)host;
    assert(!oa_native_peek_page_fade(page, alpha, 1, 0.3));
    void* first = oa_native_peek_page_fade(page, alpha, 2, 0.3);
    void* replacement = oa_native_peek_page_fade(page, alpha, 2, 0.3);
    assert(first && replacement);
    oa_native_end_peek_page_fade(first);
    CheckOpening(host.layer, @"peek.page.opacity");
    oa_native_end_peek_page_fade(replacement);
    assert(![host.layer animationForKey:@"peek.page.opacity"]);
    CheckOpening(host.layer, @"peek.open");
    oa_native_present_peek((__bridge void*)overlay, NULL);
    assert(!host.layer.mask && ![host.layer animationForKey:@"peek.open"] && root.sublayers.count == 1);
    [CATransaction commit];
  }
}
