// macOS speech services for the GPUI composer, called on the main thread.
#import <Foundation/Foundation.h>
#include <string.h>

@protocol OpenArcChatBridge
+ (id)recording;
- (void)cancel;
- (void)finish;
- (float)level;
- (NSString*)failure;
- (NSString*)transcript;
+ (NSArray<NSString*>*)dictationLanguages;
+ (NSString*)dictationKey;
+ (void)setDictationKey:(NSString*)key;
@end

static Class<OpenArcChatBridge> OpenArcChatClass(void) {
  Class bridge = NSClassFromString(@"OpenArcChat");
  return [bridge respondsToSelector:@selector(recording)] ? (Class<OpenArcChatBridge>)bridge : nil;
}

static NSString* OpenArcChatText(const char* text) {
  return text ? [NSString stringWithUTF8String:text] : @"";
}

static char* OpenArcChatCopy(NSString* text) {
  return strdup((text ?: @"").UTF8String);
}

void* oa_chat_record(void) {
  return (__bridge_retained void*)[OpenArcChatClass() recording];
}

void oa_chat_cancel(void* token) {
  [(__bridge_transfer id<OpenArcChatBridge>)token cancel];
}

float oa_chat_level(void* token) {
  return [(__bridge id<OpenArcChatBridge>)token level];
}

void oa_chat_finish(void* token) {
  [(__bridge id<OpenArcChatBridge>)token finish];
}

char* oa_chat_result(void* token, bool* failed) {
  id<OpenArcChatBridge> recording = (__bridge id<OpenArcChatBridge>)token;
  NSString* error = recording.failure;
  *failed = error != nil;
  NSString* result = error ?: recording.transcript;
  return result ? OpenArcChatCopy(result) : NULL;
}

/// Dictation Language's choices, identifier and title one after the other, one a line.
char* oa_chat_dictation_languages(void) {
  return OpenArcChatCopy([[OpenArcChatClass() dictationLanguages] componentsJoinedByString:@"\n"]);
}

char* oa_chat_dictation_key(void) {
  return OpenArcChatCopy([OpenArcChatClass() dictationKey]);
}

void oa_chat_set_dictation_key(const char* key) {
  [OpenArcChatClass() setDictationKey:OpenArcChatText(key)];
}

void oa_chat_free(char* text) {
  free(text);
}
