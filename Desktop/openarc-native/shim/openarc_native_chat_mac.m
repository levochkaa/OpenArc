// Chat for the shell (docs/chat.md). The chats, their agent, its sign-in and the panel are the AppKit interface's,
// in the Mac app the shell runs in: its `OpenArcChat` class (`Sources/Browser/GPUIShell/BrowserGPUIChat.swift`) keeps
// one store for the app and makes a panel view for each window, which the shell places beside its page. Everything
// here runs on the main thread.

#import <AppKit/AppKit.h>

#include <stdbool.h>
#include <string.h>

@protocol OpenArcChatBridge
+ (void)configureWithStartSocket:(NSString* _Nullable (^)(void))startSocket
                        openPage:(uint64_t (^)(NSString*))openPage
                       closePage:(void (^)(uint64_t))closePage
                         changed:(void (^)(void))changed;
+ (NSView*)makePanelWithEvent:(void (^)(NSString*, NSString*))event;
+ (void)showChat:(NSString*)chat inPanel:(NSView*)panel;
+ (void)setPanel:(NSView*)panel theme:(NSString*)theme blurred:(BOOL)blurred floating:(BOOL)floating
        backdrop:(NSRect)backdrop verticalPadding:(CGFloat)verticalPadding;
+ (BOOL)focusPanel:(NSView*)panel;
+ (NSString*)newChat;
+ (BOOL)isWritten:(NSString*)chat;
+ (void)sendPrompt:(NSString*)prompt toChat:(NSString*)chat;
+ (void)deleteChat:(NSString*)chat;
+ (BOOL)isSignedIn;
+ (NSArray<NSString*>*)accountRow;
+ (NSArray<NSString*>*)agentRow;
+ (NSString*)agentDetail;
+ (NSString*)accountDetail;
+ (NSArray<NSString*>*)dictationLanguages;
+ (NSString*)dictationKey;
+ (void)setDictationKey:(NSString*)key;
@end

static Class<OpenArcChatBridge> OpenArcChatClass(void) {
  Class bridge = NSClassFromString(@"OpenArcChat");
  return [bridge respondsToSelector:@selector(makePanelWithEvent:)] ? (Class<OpenArcChatBridge>)bridge : nil;
}

static NSString* OpenArcChatText(const char* text) {
  return text ? [NSString stringWithUTF8String:text] : @"";
}

static char* OpenArcChatCopy(NSString* text) {
  return strdup((text ?: @"").UTF8String);
}

typedef const char* (*OpenArcChatSocket)(void* context);
typedef uint64_t (*OpenArcChatOpenPage)(void* context, const char* url);
typedef void (*OpenArcChatClosePage)(void* context, uint64_t token);
typedef void (*OpenArcChatChanged)(void* context);
typedef void (*OpenArcChatEvent)(void* context, const char* kind, const char* argument);

/// Sets the shell's side up; false when the app has no chat (a shell outside the Mac app).
bool oa_chat_configure(OpenArcChatSocket socket, OpenArcChatOpenPage open_page, OpenArcChatClosePage close_page,
                       OpenArcChatChanged changed, void* context) {
  Class<OpenArcChatBridge> bridge = OpenArcChatClass();
  if (!bridge) return false;
  [bridge
      configureWithStartSocket:^NSString* {
        const char* path = socket(context);
        return path ? [NSString stringWithUTF8String:path] : nil;
      }
      openPage:^uint64_t(NSString* url) {
        return open_page(context, url.UTF8String);
      }
      closePage:^(uint64_t token) {
        close_page(context, token);
      }
      changed:^{
        changed(context);
      }];
  return true;
}

/// A new panel view, retained for the caller, who gives it back with oa_chat_release_panel; `event` hears of its
/// buttons ("close", "new", "select" and "delete" with a chat, "link" with an address).
void* oa_chat_make_panel(OpenArcChatEvent event, void* context) {
  NSView* panel = [OpenArcChatClass() makePanelWithEvent:^(NSString* kind, NSString* argument) {
    event(context, kind.UTF8String, argument.UTF8String);
  }];
  return panel ? (__bridge_retained void*)panel : NULL;
}

void oa_chat_release_panel(void* panel) {
  if (panel) CFRelease(panel);
}

void oa_chat_show(void* panel, const char* chat) {
  [OpenArcChatClass() showChat:OpenArcChatText(chat) inPanel:(__bridge NSView*)panel];
}

void oa_chat_set_chrome(void* panel, const char* theme, bool blurred, bool floating, const float* bounds, float vertical_padding) {
  [OpenArcChatClass() setPanel:(__bridge NSView*)panel
                        theme:OpenArcChatText(theme)
                      blurred:blurred
                     floating:floating
                     backdrop:NSMakeRect(bounds[0], bounds[1], bounds[2], bounds[3])
              verticalPadding:vertical_padding];
}

bool oa_chat_focus(void* panel) {
  return [OpenArcChatClass() focusPanel:(__bridge NSView*)panel];
}

char* oa_chat_new_id(void) {
  return OpenArcChatCopy([OpenArcChatClass() newChat]);
}

bool oa_chat_is_written(const char* chat) {
  return [OpenArcChatClass() isWritten:OpenArcChatText(chat)];
}

void oa_chat_send(const char* prompt, const char* chat) {
  [OpenArcChatClass() sendPrompt:OpenArcChatText(prompt) toChat:OpenArcChatText(chat)];
}

void oa_chat_delete(const char* chat) {
  [OpenArcChatClass() deleteChat:OpenArcChatText(chat)];
}

bool oa_chat_signed_in(void) {
  return [OpenArcChatClass() isSignedIn];
}

/// Settings' rows, one string a line: the account's (0) or the agent's (1), then their details (2, 3).
char* oa_chat_settings_text(int which) {
  Class<OpenArcChatBridge> bridge = OpenArcChatClass();
  switch (which) {
    case 0:
      return OpenArcChatCopy([[bridge accountRow] componentsJoinedByString:@"\n"]);
    case 1:
      return OpenArcChatCopy([[bridge agentRow] componentsJoinedByString:@"\n"]);
    case 2:
      return OpenArcChatCopy([bridge accountDetail]);
    default:
      return OpenArcChatCopy([bridge agentDetail]);
  }
}

/// One of Settings' buttons: "signIn", "cancelSignIn", "signOut", "showFiles", "installAgent", "cancelInstall",
/// "removeAgent".
void oa_chat_command(const char* name) {
  Class bridge = NSClassFromString(@"OpenArcChat");
  SEL selector = NSSelectorFromString(OpenArcChatText(name));
  if ([bridge respondsToSelector:selector]) {
    ((void (*)(id, SEL))[bridge methodForSelector:selector])(bridge, selector);
  }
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
