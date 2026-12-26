// What keeps the windowless check of the shell (openarc-shell's `ui_check`) apart from the person's Mac. Built only for
// it.
#import <AppKit/AppKit.h>
#import <objc/runtime.h>

/// The app's defaults in memory. What was never set reads as the system has it, such as `-AppleLanguages` of the
/// command line. The typed accessors all go through these three.
@interface OpenArcCheckDefaults : NSUserDefaults
@end

@implementation OpenArcCheckDefaults {
  NSMutableDictionary<NSString*, id>* _values;
}

- (id)objectForKey:(NSString*)key {
  @synchronized(self) {
    return _values[key] ?: [super objectForKey:key];
  }
}

- (void)setObject:(id)value forKey:(NSString*)key {
  [self willChangeValueForKey:key];
  @synchronized(self) {
    _values = _values ?: [NSMutableDictionary dictionary];
    _values[key] = value;
  }
  [self didChangeValueForKey:key];
  [NSNotificationCenter.defaultCenter postNotificationName:NSUserDefaultsDidChangeNotification object:self];
}

- (void)removeObjectForKey:(NSString*)key {
  [self setObject:nil forKey:key];
}
@end

static void Answer(Class type, SEL getter, id answer) {
  method_setImplementation(class_getClassMethod(type, getter), imp_implementationWithBlock(^(id _) {
                             return answer;
                           }));
}

void oa_ui_check_keep_apart(void) {
  @autoreleasepool {
    Answer(NSUserDefaults.class, @selector(standardUserDefaults), [[OpenArcCheckDefaults alloc] init]);
    Answer(NSPasteboard.class, @selector(generalPasteboard), [NSPasteboard pasteboardWithUniqueName]);
  }
}
