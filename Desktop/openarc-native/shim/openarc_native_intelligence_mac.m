// Apple Intelligence for the shell. FoundationModels is Swift only, and the shell builds without Swift (on the Linux
// build host too), so the Mac app it runs in answers: its `OpenArcIntelligence` class
// (`Sources/Browser/GPUIShell/BrowserGPUIIntelligence.swift`) runs the AppKit interface's own prompts on the model on
// this Mac. Requests and answers are JSON; callbacks come on the main thread.

#import <Foundation/Foundation.h>

#include <stdbool.h>
#include <string.h>

@protocol OpenArcIntelligenceCancellable
- (void)cancel;
@end

@protocol OpenArcIntelligenceBridge
+ (NSString*)availability;
+ (nullable NSString*)unavailableMessage;
+ (void)openSystemSettings;
+ (nullable NSString*)script:(NSString*)name;
+ (void)runTask:(NSString*)task
        request:(NSString*)request
     completion:(void (^)(NSString* _Nullable answer, NSString* _Nullable error))completion;
+ (id<OpenArcIntelligenceCancellable>)streamTask:(NSString*)task
                                         request:(NSString*)request
                                         partial:(void (^)(NSString* text))partial
                                      completion:(void (^)(NSString* _Nullable error))completion;
@end

static Class<OpenArcIntelligenceBridge> OpenArcIntelligenceClass(void) {
  Class bridge = NSClassFromString(@"OpenArcIntelligence");
  return [bridge respondsToSelector:@selector(availability)] ? (Class<OpenArcIntelligenceBridge>)bridge : nil;
}

static char* OpenArcIntelligenceCopy(NSString* text) {
  return text ? strdup(text.UTF8String) : NULL;
}

/// "available", "notEnabled", "notReady", "notEligible", or NULL when the app has no bridge.
char* oa_intelligence_availability(void) {
  return OpenArcIntelligenceCopy([OpenArcIntelligenceClass() availability]);
}

/// What to say while the model cannot run, or NULL.
char* oa_intelligence_unavailable_message(void) {
  return OpenArcIntelligenceCopy([OpenArcIntelligenceClass() unavailableMessage]);
}

/// System Settings at Apple Intelligence & Siri.
void oa_intelligence_open_settings(void) {
  [OpenArcIntelligenceClass() openSystemSettings];
}

/// A script a task reads the page with, by name, or NULL.
char* oa_intelligence_script(const char* name) {
  return OpenArcIntelligenceCopy([OpenArcIntelligenceClass() script:[NSString stringWithUTF8String:name]]);
}

typedef void (*OpenArcIntelligenceDone)(void* context, const char* answer, const char* error);

/// Runs `task`; `done` gets the answer, or NULL and why there is none (NULL too for a request made wrong), once.
void oa_intelligence_run(const char* task, const char* request, OpenArcIntelligenceDone done, void* context) {
  Class<OpenArcIntelligenceBridge> bridge = OpenArcIntelligenceClass();
  if (!bridge) {
    done(context, NULL, NULL);
    return;
  }
  [bridge runTask:[NSString stringWithUTF8String:task]
          request:[NSString stringWithUTF8String:request]
       completion:^(NSString* answer, NSString* error) {
         done(context, answer.UTF8String, error.UTF8String);
       }];
}

typedef void (*OpenArcIntelligencePartial)(void* context, const char* text);
typedef void (*OpenArcIntelligenceFinished)(void* context, const char* error);
typedef void (*OpenArcIntelligenceRelease)(void* context);

/// A streamed answer and the shell's callbacks for it; `context` goes back through `release` once, after the end
/// or a cancel.
@interface OpenArcIntelligenceStream : NSObject
@property(nonatomic) id<OpenArcIntelligenceCancellable> task;
@property(nonatomic) void* context;
@property(nonatomic) OpenArcIntelligencePartial partial;
@property(nonatomic) OpenArcIntelligenceFinished finished;
@property(nonatomic) OpenArcIntelligenceRelease releaseContext;
@property(nonatomic) BOOL ended;
@end

@implementation OpenArcIntelligenceStream

- (void)end {
  if (self.ended) {
    return;
  }
  self.ended = YES;
  self.releaseContext(self.context);
}

@end

/// Streams `task`'s text: `partial` gets all of it so far, `finished` NULL at the end or why it stopped. The
/// answer is a handle for `oa_intelligence_cancel`, which the shell calls once, also after the end.
void* oa_intelligence_stream(const char* task, const char* request, OpenArcIntelligencePartial partial,
                             OpenArcIntelligenceFinished finished, OpenArcIntelligenceRelease release,
                             void* context) {
  OpenArcIntelligenceStream* stream = [[OpenArcIntelligenceStream alloc] init];
  stream.context = context;
  stream.partial = partial;
  stream.finished = finished;
  stream.releaseContext = release;
  Class<OpenArcIntelligenceBridge> bridge = OpenArcIntelligenceClass();
  if (!bridge) {
    finished(context, NULL);
    [stream end];
    return (__bridge_retained void*)stream;
  }
  __weak OpenArcIntelligenceStream* weakStream = stream;
  stream.task = [bridge streamTask:[NSString stringWithUTF8String:task]
                           request:[NSString stringWithUTF8String:request]
                           partial:^(NSString* text) {
                             OpenArcIntelligenceStream* current = weakStream;
                             if (current && !current.ended) {
                               current.partial(current.context, text.UTF8String);
                             }
                           }
                        completion:^(NSString* error) {
                          OpenArcIntelligenceStream* current = weakStream;
                          if (current && !current.ended) {
                            current.finished(current.context, error.UTF8String);
                            [current end];
                          }
                        }];
  return (__bridge_retained void*)stream;
}

/// Stops the stream if it still runs and lets go of it.
void oa_intelligence_cancel(void* handle) {
  OpenArcIntelligenceStream* stream = (__bridge_transfer OpenArcIntelligenceStream*)handle;
  if (!stream.ended) {
    [stream.task cancel];
    [stream end];
  }
}
