// What keeps the windowless check of the shell (openarc-shell's `ui_check`) apart from the person's Mac. Built only for
// it.
#import <AppKit/AppKit.h>
#import <objc/runtime.h>

/// The app's defaults in a file of the check's own, which its next start reads. What was never set reads as the system
/// has it, such as `-AppleLanguages` of the command line. The typed accessors all go through these three.
@interface OpenArcCheckDefaults : NSUserDefaults
@property(nonatomic, copy) NSURL* file;
@end

@implementation OpenArcCheckDefaults {
  NSMutableDictionary<NSString*, id>* _values;
}

- (void)setFile:(NSURL*)file {
  _file = [file copy];
  _values = [[NSDictionary dictionaryWithContentsOfURL:file error:nil] mutableCopy] ?: [NSMutableDictionary dictionary];
}

- (id)objectForKey:(NSString*)key {
  @synchronized(self) {
    return _values[key] ?: [super objectForKey:key];
  }
}

- (void)setObject:(id)value forKey:(NSString*)key {
  [self willChangeValueForKey:key];
  @synchronized(self) {
    _values[key] = value;
    [_values writeToURL:_file error:nil];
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

void oa_ui_check_keep_apart(const char* file) {
  @autoreleasepool {
    OpenArcCheckDefaults* defaults = [[OpenArcCheckDefaults alloc] init];
    defaults.file = [NSURL fileURLWithPath:@(file)];
    Answer(NSUserDefaults.class, @selector(standardUserDefaults), defaults);
    Answer(NSPasteboard.class, @selector(generalPasteboard), [NSPasteboard pasteboardWithUniqueName]);
  }
}
