// What the shell's page tools need from macOS: the locale's numbers, Handoff, and Notify Me's notifications.

#import <Cocoa/Cocoa.h>
#import "openarc_native_alert_mac.h"
#import <UniformTypeIdentifiers/UniformTypeIdentifiers.h>
#import <UserNotifications/UserNotifications.h>
#import <objc/runtime.h>

static char* OpenArcCopyString(NSString* value) {
  return value.length ? strdup(value.UTF8String) : NULL;
}

/// The locale's thousands separator and decimal mark, a line each. The caller frees it with `oa_native_free`.
char* oa_page_tools_number_separators(void) {
  @autoreleasepool {
    NSNumberFormatter* formatter = [[NSNumberFormatter alloc] init];
    formatter.locale = NSLocale.autoupdatingCurrentLocale;
    formatter.numberStyle = NSNumberFormatterDecimalStyle;
    NSString* grouping = formatter.usesGroupingSeparator ? formatter.groupingSeparator : @"";
    return strdup([NSString stringWithFormat:@"%@\n%@", grouping ?: @"", formatter.decimalSeparator ?: @"."].UTF8String);
  }
}

/// An amount of a currency as the locale writes it, with at most `fraction` digits after the mark.
char* oa_page_tools_format_currency(double value, const char* code, int fraction) {
  @autoreleasepool {
    NSNumberFormatter* formatter = [[NSNumberFormatter alloc] init];
    formatter.locale = NSLocale.autoupdatingCurrentLocale;
    formatter.numberStyle = NSNumberFormatterCurrencyStyle;
    formatter.currencyCode = [NSString stringWithUTF8String:code];
    formatter.maximumFractionDigits = fraction;
    return OpenArcCopyString([formatter stringFromNumber:@(value)]);
  }
}

/// The currency's name in the locale's language, as "US Dollar".
char* oa_page_tools_currency_name(const char* code) {
  @autoreleasepool {
    NSString* currency = [NSString stringWithUTF8String:code];
    return OpenArcCopyString([NSLocale.autoupdatingCurrentLocale localizedStringForCurrencyCode:currency]);
  }
}

/// Whether temperatures show in Fahrenheit: the unit chosen in System Settings, else the region's.
bool oa_page_tools_uses_fahrenheit(void) {
  @autoreleasepool {
    NSMeasurementFormatter* formatter = [[NSMeasurementFormatter alloc] init];
    formatter.locale = NSLocale.autoupdatingCurrentLocale;
    NSMeasurement* zero = [[NSMeasurement alloc] initWithDoubleValue:0 unit:NSUnitTemperature.celsius];
    return [[formatter stringFromMeasurement:zero] containsString:@"F"];
  }
}

/// The Mac's time zone, as "Europe/Moscow".
char* oa_page_tools_time_zone(void) {
  @autoreleasepool {
    return OpenArcCopyString(NSTimeZone.localTimeZone.name);
  }
}

/// The locale's language code, as "en".
char* oa_page_tools_language(void) {
  @autoreleasepool {
    return OpenArcCopyString(NSLocale.autoupdatingCurrentLocale.languageCode);
  }
}

/// The person's languages, first first, one per line ("en-US\nru").
char* oa_page_tools_preferred_languages(void) {
  @autoreleasepool {
    return OpenArcCopyString([NSLocale.preferredLanguages componentsJoinedByString:@"\n"]);
  }
}

/// Ignore this app's own AppleLanguages override when labeling the system choice.
char* oa_page_tools_system_languages(void) {
  @autoreleasepool {
    NSDictionary* global = [NSUserDefaults.standardUserDefaults persistentDomainForName:NSGlobalDomain];
    return OpenArcCopyString([global[@"AppleLanguages"] componentsJoinedByString:@"\n"]);
  }
}

/// A time of day, in minutes from midnight, as the locale writes a short time ("4:10 PM").
char* oa_page_tools_short_time(int minute_of_day) {
  @autoreleasepool {
    NSDateComponents* components = [[NSDateComponents alloc] init];
    components.hour = minute_of_day / 60;
    components.minute = minute_of_day % 60;
    NSDate* date = [NSCalendar.currentCalendar dateFromComponents:components] ?: NSDate.date;
    NSDateFormatter* formatter = [[NSDateFormatter alloc] init];
    formatter.locale = NSLocale.autoupdatingCurrentLocale;
    formatter.dateStyle = NSDateFormatterNoStyle;
    formatter.timeStyle = NSDateFormatterShortStyle;
    return OpenArcCopyString([formatter stringFromDate:date]);
  }
}

// MARK: - AppleScript and App Intents

typedef void (^OpenArcReply)(NSString* value);
typedef void (^OpenArcRequest)(NSString* operation, NSString* target, NSString* value, OpenArcReply reply);

@protocol OpenArcAutomationBridge
+ (void)registerWindow:(NSWindow*)window incognito:(BOOL)incognito request:(OpenArcRequest)request;
+ (void)updateActivity:(NSWindow*)window title:(NSString*)title url:(NSString*)url tabID:(NSString*)tabID;
+ (NSArray*)appleScriptWindows;
+ (void)insertInAppleScriptWindows:(id)window;
+ (void)insertInAppleScriptTabs:(id)tab;
@end

static Class<OpenArcAutomationBridge> OpenArcAutomationClass(void) {
  return (Class<OpenArcAutomationBridge>)NSClassFromString(@"OpenArcAutomation");
}

// GPUI owns the application delegate. Let Cocoa Scripting route only the dictionary's two collections to Swift.
static void OpenArcInstallScripting(Class<OpenArcAutomationBridge> bridge) {
  Class delegate = [NSApp.delegate class];
  if (!delegate || class_getInstanceMethod(delegate, @selector(appleScriptWindows))) {
    return;
  }
  SEL handles = @selector(application:delegateHandlesKey:);
  Method existing = class_getInstanceMethod(delegate, handles);
  typedef BOOL (*HandlesKey)(id, SEL, NSApplication*, NSString*);
  HandlesKey previous = existing ? (HandlesKey)method_getImplementation(existing) : NULL;
  IMP handlesKey = imp_implementationWithBlock(^BOOL(id self, NSApplication* app, NSString* key) {
    return [key isEqualToString:@"appleScriptWindows"] || [key isEqualToString:@"appleScriptTabs"] ||
           (previous && previous(self, handles, app, key));
  });
  const char* signature = protocol_getMethodDescription(@protocol(NSApplicationDelegate), handles, NO, YES).types;
  class_replaceMethod(delegate, handles, handlesKey, signature ?: (@encode(BOOL)[0] == 'B' ? "B@:@@" : "c@:@@"));
  class_addMethod(delegate, @selector(appleScriptWindows), imp_implementationWithBlock(^NSArray*(__unused id self) {
    return [bridge appleScriptWindows];
  }), "@@:");
  class_addMethod(delegate, NSSelectorFromString(@"appleScriptTabs"), imp_implementationWithBlock(^NSArray*(__unused id self) {
    return @[];
  }), "@@:");
  class_addMethod(delegate, @selector(insertInAppleScriptWindows:), imp_implementationWithBlock(^(__unused id self, id window) {
    [bridge insertInAppleScriptWindows:window];
  }), "v@:@");
  class_addMethod(delegate, NSSelectorFromString(@"insertInAppleScriptWindows:atIndex:"),
                  imp_implementationWithBlock(^(__unused id self, id window, __unused NSUInteger index) {
                    [bridge insertInAppleScriptWindows:window];
                  }), "v@:@Q");
  class_addMethod(delegate, @selector(insertInAppleScriptTabs:), imp_implementationWithBlock(^(__unused id self, id tab) {
    [bridge insertInAppleScriptTabs:tab];
  }), "v@:@");
  class_addMethod(delegate, NSSelectorFromString(@"insertInAppleScriptTabs:atIndex:"),
                  imp_implementationWithBlock(^(__unused id self, id tab, __unused NSUInteger index) {
                    [bridge insertInAppleScriptTabs:tab];
                  }), "v@:@Q");
}

static void OpenArcAnswer(void* context, const char* value) {
  OpenArcReply reply = (__bridge_transfer OpenArcReply)context;
  reply(value ? [NSString stringWithUTF8String:value] : nil);
}

typedef void (*OpenArcDispatch)(uint64_t key, const char*, const char*, const char*, void (*)(void*, const char*), void*);

void oa_page_tools_automation(void* view, uint64_t key, bool incognito, OpenArcDispatch send) {
  NSWindow* window = ((__bridge NSView*)view).window;
  Class<OpenArcAutomationBridge> bridge = OpenArcAutomationClass();
  if (!window || !bridge) {
    return;
  }
  OpenArcInstallScripting(bridge);
  [bridge registerWindow:window incognito:incognito request:^(NSString* op, NSString* target, NSString* value,
                                                              OpenArcReply reply) {
    // Let the current script command suspend before the engine can resume it, even on synchronous failure.
    OpenArcReply finish = reply;
    if ([op isEqualToString:@"execute"] || [op isEqualToString:@"reader"]) {
      finish = ^(NSString* answer) {
        dispatch_async(dispatch_get_main_queue(), ^{ reply(answer); });
      };
    }
    send(key, op.UTF8String, target.UTF8String, value.UTF8String, OpenArcAnswer, (__bridge_retained void*)[finish copy]);
  }];
}

// MARK: - Handoff

/// The window holding `view` offers `url` with `title` to the person's other devices; a NULL address offers
/// nothing. The key window's activity is the current one, as AppKit's `BrowserHandoff` keeps it.
void oa_page_tools_set_activity(void* view, const char* url, const char* title, const char* tab) {
  @autoreleasepool {
    NSWindow* window = ((__bridge NSView*)view).window;
    if (!window) {
      return;
    }
    Class<OpenArcAutomationBridge> bridge = OpenArcAutomationClass();
    if (bridge) {
      [bridge updateActivity:window title:[NSString stringWithUTF8String:title]
                         url:url ? [NSString stringWithUTF8String:url] : nil
                       tabID:tab ? [NSString stringWithUTF8String:tab] : nil];
      return;
    }
    NSURL* address = url ? [NSURL URLWithString:[NSString stringWithUTF8String:url]] : nil;
    if (!address) {
      [window.userActivity invalidate];
      window.userActivity = nil;
      return;
    }
    NSUserActivity* activity = window.userActivity ?: [[NSUserActivity alloc] initWithActivityType:NSUserActivityTypeBrowsingWeb];
    activity.webpageURL = address;
    activity.title = [NSString stringWithUTF8String:title];
    activity.eligibleForHandoff = YES;
    activity.eligibleForSearch = NO;
    activity.needsSave = YES;
    if (window.userActivity != activity) {
      window.userActivity = activity;
    }
    if (window.isKeyWindow) {
      [activity becomeCurrent];
    }
  }
}

static void (*OpenArcOpenLink)(const char*);
/// Links that came before the shell could open them (a link that starts the app), kept until it can.
static NSMutableArray<NSString*>* OpenArcWaitingLinks;

static void OpenArcDeliverLink(NSString* url) {
  if (OpenArcOpenLink) {
    OpenArcOpenLink(url.UTF8String);
    return;
  }
  if (!OpenArcWaitingLinks) {
    OpenArcWaitingLinks = [NSMutableArray array];
  }
  [OpenArcWaitingLinks addObject:[url copy]];
}

static BOOL OpenArcOpenHandedOver(NSURL* url) {
  NSString* scheme = url.scheme.lowercaseString;
  if (![scheme isEqualToString:@"http"] && ![scheme isEqualToString:@"https"]) {
    return NO;
  }
  OpenArcDeliverLink(url.absoluteString);
  return YES;
}

/// Whether the person chose a site for email links (`browser.settings.protocolHandlers`, `[{scheme, url, host}]`).
static BOOL OpenArcSiteHandlesEmail(void) {
  NSString* json = [NSUserDefaults.standardUserDefaults stringForKey:@"browser.settings.protocolHandlers"];
  NSData* data = [json dataUsingEncoding:NSUTF8StringEncoding];
  NSArray* handlers = data ? [NSJSONSerialization JSONObjectWithData:data options:0 error:nil] : nil;
  if (![handlers isKindOfClass:NSArray.class]) {
    return NO;
  }
  for (NSDictionary* handler in handlers) {
    if ([handler isKindOfClass:NSDictionary.class] && [handler[@"scheme"] isEqual:@"mailto"]) {
      return YES;
    }
  }
  return NO;
}

static BOOL OpenArcTakesLink(NSURL* url) {
  NSString* scheme = url.scheme.lowercaseString;
  // An email link, once Settings ▸ Links lets OpenArc take them and a site opens them: the shell opens that site.
  return [scheme isEqualToString:@"http"] || [scheme isEqualToString:@"https"] || [scheme isEqualToString:@"file"] ||
         [scheme isEqualToString:@"openarc"] ||
         ([scheme isEqualToString:@"mailto"] &&
          [NSUserDefaults.standardUserDefaults boolForKey:@"browser.settings.opensEmailLinksFromOtherApps"] &&
          OpenArcSiteHandlesEmail());
}

/// Takes the links the `GetURL` and `OpenDocuments` Apple events bring, from before the app finishes launching: the
/// one that starts the app comes then, before any delegate of the engine or GPUI could take it.
@interface OpenArcLaunchLinks : NSObject
@end

@implementation OpenArcLaunchLinks

/// An event's link, or each of its list's.
static NSArray<NSURL*>* OpenArcEventURLs(NSAppleEventDescriptor* event) {
  NSAppleEventDescriptor* direct = [event paramDescriptorForKeyword:keyDirectObject];
  NSMutableArray<NSURL*>* urls = [NSMutableArray array];
  NSInteger count = direct.descriptorType == typeAEList ? direct.numberOfItems : 0;
  for (NSInteger index = count ? 1 : 0; index <= count; index++) {
    NSAppleEventDescriptor* item = count ? [direct descriptorAtIndex:index] : direct;
    NSString* text = item.stringValue;
    if (!text && item.data) {
      text = [[NSString alloc] initWithData:item.data encoding:NSUTF8StringEncoding];
    }
    NSURL* url = text ? [NSURL URLWithString:text] : nil;
    if (url) {
      [urls addObject:url];
    }
    if (!count) {
      break;
    }
  }
  return urls;
}

- (void)openURLsOfEvent:(NSAppleEventDescriptor*)event withReplyEvent:(NSAppleEventDescriptor*)reply {
  NSMutableArray<NSURL*>* others = [NSMutableArray array];
  for (NSURL* url in OpenArcEventURLs(event)) {
    if (OpenArcTakesLink(url)) {
      OpenArcDeliverLink(url.absoluteString);
    } else if ([url.scheme.lowercaseString isEqualToString:@"mailto"]) {
      // No site handles email now. Address Mail directly so Launch Services cannot send it back here.
      NSWorkspace* workspace = NSWorkspace.sharedWorkspace;
      NSURL* mail = [workspace URLForApplicationWithBundleIdentifier:@"com.apple.mail"];
      if (mail && ![NSProcessInfo.processInfo.arguments containsObject:@"--no-activate"]) {
        [workspace openURLs:@[ url ] withApplicationAtURL:mail
              configuration:NSWorkspaceOpenConfiguration.configuration completionHandler:nil];
      }
    } else {
      [others addObject:url];
    }
  }
  // Anything else goes where AppKit would send it.
  id delegate = NSApp.delegate;
  if (others.count && [delegate respondsToSelector:@selector(application:openURLs:)]) {
    [delegate application:NSApp openURLs:others];
  }
}

@end

/// Takes `GetURL` and `OpenDocuments` Apple events as the app finishes launching, before the engine's application or
/// GPUI could: the link that starts the app waits for the shell's first window. AppKit sets its own handlers as it
/// finishes launching, so ours go in as it is about to, as an app's delegate would in
/// `applicationWillFinishLaunching:`, and again at once when the app already runs.
void oa_page_tools_capture_launch_links(void) {
  static OpenArcLaunchLinks* links;
  if (links) {
    return;
  }
  links = [[OpenArcLaunchLinks alloc] init];
  void (^install)(void) = ^{
    NSAppleEventManager* manager = NSAppleEventManager.sharedAppleEventManager;
    [manager setEventHandler:links
                 andSelector:@selector(openURLsOfEvent:withReplyEvent:)
               forEventClass:kInternetEventClass
                  andEventID:kAEGetURL];
    [manager setEventHandler:links
                 andSelector:@selector(openURLsOfEvent:withReplyEvent:)
               forEventClass:kCoreEventClass
                  andEventID:kAEOpenDocuments];
  };
  install();
  [NSNotificationCenter.defaultCenter addObserverForName:NSApplicationWillFinishLaunchingNotification
                                                  object:nil
                                                   queue:nil
                                              usingBlock:^(NSNotification* notification) {
                                                (void)notification;
                                                install();
                                              }];
}

/// From now on the app's delegate (GPUI's, or the Chrome engine's, which would open the page in a window of its own)
/// keeps the links other apps open with OpenArc and the pages other devices hand over for the shell, and hands
/// anything else to what it did before. Links that come before `oa_page_tools_handle_links` wait for it: the one
/// that starts the app comes as it finishes launching, before the first window.
void oa_page_tools_capture_links(void) {
  static BOOL captured;
  Class delegate = [NSApp.delegate class];
  if (captured || !delegate) {
    return;
  }
  captured = YES;

  SEL continueSelector = @selector(application:continueUserActivity:restorationHandler:);
  typedef BOOL (*Continue)(id, SEL, NSApplication*, NSUserActivity*, id);
  Method existing = class_getInstanceMethod(delegate, continueSelector);
  Continue original = existing ? (Continue)method_getImplementation(existing) : NULL;
  IMP continueActivity = imp_implementationWithBlock(^BOOL(id self, NSApplication* app, NSUserActivity* activity,
                                                           id handler) {
    if ([activity.activityType isEqualToString:NSUserActivityTypeBrowsingWeb] && activity.webpageURL) {
      return activity.webpageURL.host.length > 0 && OpenArcOpenHandedOver(activity.webpageURL);
    }
    return original ? original(self, continueSelector, app, activity, handler) : NO;
  });
  if (existing) {
    method_setImplementation(existing, continueActivity);
  } else {
    class_addMethod(delegate, continueSelector, continueActivity, "c@:@@@?");
  }
  SEL openSelector = @selector(application:openURLs:);
  typedef void (*OpenURLs)(id, SEL, NSApplication*, NSArray<NSURL*>*);
  Method existingOpen = class_getInstanceMethod(delegate, openSelector);
  OpenURLs originalOpen = existingOpen ? (OpenURLs)method_getImplementation(existingOpen) : NULL;
  IMP openURLs = imp_implementationWithBlock(^(id self, NSApplication* app, NSArray<NSURL*>* urls) {
    NSMutableArray<NSURL*>* others = [NSMutableArray array];
    for (NSURL* url in urls) {
      if (OpenArcTakesLink(url)) {
        OpenArcDeliverLink(url.absoluteString);
      } else {
        [others addObject:url];
      }
    }
    if (others.count > 0 && originalOpen) {
      originalOpen(self, openSelector, app, others);
    }
  });
  if (existingOpen) {
    method_setImplementation(existingOpen, openURLs);
  } else {
    class_addMethod(delegate, openSelector, openURLs, "v@:@@");
  }
  SEL willSelector = @selector(application:willContinueUserActivityWithType:);
  typedef BOOL (*WillContinue)(id, SEL, NSApplication*, NSString*);
  Method existingWill = class_getInstanceMethod(delegate, willSelector);
  WillContinue originalWill = existingWill ? (WillContinue)method_getImplementation(existingWill) : NULL;
  IMP willContinue = imp_implementationWithBlock(^BOOL(id self, NSApplication* app, NSString* type) {
    if ([type isEqualToString:NSUserActivityTypeBrowsingWeb]) {
      return YES;
    }
    return originalWill ? originalWill(self, willSelector, app, type) : NO;
  });
  if (existingWill) {
    method_setImplementation(existingWill, willContinue);
  } else {
    class_addMethod(delegate, willSelector, willContinue, "c@:@@");
  }
}

/// Links other apps open with OpenArc, a page handed over from another device, and a Notify Me notification clicked
/// go to `open` on the main thread, those that waited first.
void oa_page_tools_handle_links(void (*open)(const char*)) {
  oa_page_tools_capture_links();
  OpenArcOpenLink = open;
  NSArray<NSString*>* waiting = OpenArcWaitingLinks;
  OpenArcWaitingLinks = nil;
  for (NSString* url in waiting) {
    open(url.UTF8String);
  }
}

// MARK: - Notifications

static NSString* const OpenArcPageWatchURLKey = @"openArcPageWatchURL";

/// Shows Notify Me's notifications while OpenArc is in front, and opens the page of the one clicked.
@interface OpenArcPageWatchNotifications : NSObject <UNUserNotificationCenterDelegate>
@end

@implementation OpenArcPageWatchNotifications

- (void)userNotificationCenter:(UNUserNotificationCenter*)center
       willPresentNotification:(UNNotification*)notification
         withCompletionHandler:(void (^)(UNNotificationPresentationOptions))completionHandler {
  completionHandler(UNNotificationPresentationOptionBanner | UNNotificationPresentationOptionSound |
                    UNNotificationPresentationOptionList);
}

- (void)userNotificationCenter:(UNUserNotificationCenter*)center
    didReceiveNotificationResponse:(UNNotificationResponse*)response
             withCompletionHandler:(void (^)(void))completionHandler {
  NSString* address = response.notification.request.content.userInfo[OpenArcPageWatchURLKey];
  completionHandler();
  NSURL* url = address ? [NSURL URLWithString:address] : nil;
  if (url) {
    dispatch_async(dispatch_get_main_queue(), ^{
      [NSApp activateIgnoringOtherApps:YES];
      OpenArcOpenHandedOver(url);
    });
  }
}

@end

static OpenArcPageWatchNotifications* OpenArcNotificationDelegate(void) {
  static OpenArcPageWatchNotifications* delegate;
  static dispatch_once_t once;
  dispatch_once(&once, ^{
    delegate = [[OpenArcPageWatchNotifications alloc] init];
    UNUserNotificationCenter* center = UNUserNotificationCenter.currentNotificationCenter;
    if (!center.delegate) {
      center.delegate = delegate;
    }
  });
  return delegate;
}

/// Asks for leave to notify, while the person is there to answer.
void oa_page_tools_request_notifications(void) {
  OpenArcNotificationDelegate();
  [UNUserNotificationCenter.currentNotificationCenter
      requestAuthorizationWithOptions:UNAuthorizationOptionAlert | UNAuthorizationOptionSound
                    completionHandler:^(__unused BOOL granted, __unused NSError* error){
                    }];
}

@protocol OpenArcSiteAuthorization
+ (void)authorize:(NSArray<NSString*>*)kinds completion:(void (^)(BOOL allowed, BOOL notificationsOff))completion;
@end

/// The Swift host owns the location manager and the system authorization requests.
/// Its completion and the page decision both run on the main thread.
void oa_page_tools_authorize_site(const char* names, const char* warning, void* context,
                                  void (*finish)(void*, bool)) {
  Class<OpenArcSiteAuthorization> host = NSClassFromString(@"OpenArcSiteAuthorization");
  if (!host) {
    finish(context, false);
    return;
  }
  NSArray* messages = [[NSString stringWithUTF8String:warning] componentsSeparatedByString:@"\n"];
  [host authorize:[[NSString stringWithUTF8String:names] componentsSeparatedByString:@","]
       completion:^(BOOL allowed, BOOL notificationsOff) {
         finish(context, allowed);
         if (!notificationsOff || messages.count != 4) return;
         OAPerformOnMainRunLoop(^{
           OAAlert* alert = [[OAAlert alloc] init];
           alert.messageText = messages[0];
           alert.informativeText = messages[1];
           [alert addButtonWithTitle:messages[2]];
           [alert addCancelButtonWithTitle:messages[3]];
           if ([alert runModal] == NSAlertFirstButtonReturn) {
             NSString* url = [@"x-apple.systempreferences:com.apple.Notifications-Settings.extension?id="
                 stringByAppendingString:NSBundle.mainBundle.bundleIdentifier ?: @""];
             [NSWorkspace.sharedWorkspace openURL:[NSURL URLWithString:url]];
           }
         });
       }];
}

/// Tells the person what a watched page shows now; a click opens `url`.
void oa_page_tools_notify(const char* identifier, const char* title, const char* body, const char* url) {
  @autoreleasepool {
    OpenArcNotificationDelegate();
    UNMutableNotificationContent* content = [[UNMutableNotificationContent alloc] init];
    content.title = [NSString stringWithUTF8String:title];
    content.body = [NSString stringWithUTF8String:body];
    content.userInfo = @{OpenArcPageWatchURLKey : [NSString stringWithUTF8String:url]};
    UNNotificationRequest* request =
        [UNNotificationRequest requestWithIdentifier:[NSString stringWithUTF8String:identifier]
                                             content:content
                                             trigger:nil];
    UNUserNotificationCenter* center = UNUserNotificationCenter.currentNotificationCenter;
    [center getNotificationSettingsWithCompletionHandler:^(UNNotificationSettings* settings) {
      if (settings.authorizationStatus == UNAuthorizationStatusAuthorized ||
          settings.authorizationStatus == UNAuthorizationStatusProvisional) {
        [center addNotificationRequest:request withCompletionHandler:nil];
      }
    }];
  }
}

// MARK: - Sheets

/// A push button that runs a block, as the AppKit interface's `BrowserActionButton`.
@interface OpenArcSheetButton : NSButton
@property(nonatomic, copy) void (^onAction)(void);
@end

@implementation OpenArcSheetButton

+ (instancetype)buttonWithTitle:(NSString*)title action:(void (^)(void))action {
  OpenArcSheetButton* button = [[OpenArcSheetButton alloc] initWithFrame:NSZeroRect];
  button.title = title;
  button.bezelStyle = NSBezelStyleRounded;
  [button setButtonType:NSButtonTypeMomentaryPushIn];
  button.onAction = action;
  button.target = button;
  button.action = @selector(activate);
  return button;
}

- (void)activate {
  if (self.onAction) {
    self.onAction();
  }
}

@end

/// A label, as the AppKit interface's `BrowserNativeControls.label`.
static NSTextField* OpenArcLabel(NSString* text, CGFloat size, NSFontWeight weight, NSColor* color, BOOL wraps) {
  NSTextField* label = wraps ? [NSTextField wrappingLabelWithString:text] : [NSTextField labelWithString:text];
  label.font = [NSFont systemFontOfSize:size weight:weight];
  label.textColor = color;
  [label setContentCompressionResistancePriority:NSLayoutPriorityDefaultLow
                                  forOrientation:NSLayoutConstraintOrientationHorizontal];
  return label;
}

static NSStackView* OpenArcStack(NSArray<NSView*>* views, NSUserInterfaceLayoutOrientation orientation, CGFloat spacing) {
  NSStackView* stack = [NSStackView stackViewWithViews:views];
  stack.orientation = orientation;
  stack.spacing = spacing;
  stack.alignment = orientation == NSUserInterfaceLayoutOrientationVertical ? NSLayoutAttributeLeading
                                                                           : NSLayoutAttributeCenterY;
  return stack;
}

static NSImageView* OpenArcSymbolView(NSString* name, CGFloat size, NSFontWeight weight) {
  NSImageView* view = [NSImageView imageViewWithImage:[NSImage imageWithSystemSymbolName:name
                                                                accessibilityDescription:nil] ?: [[NSImage alloc] init]];
  view.symbolConfiguration = [NSImageSymbolConfiguration configurationWithPointSize:size weight:weight];
  view.contentTintColor = NSColor.controlAccentColor;
  return view;
}

/// Puts `controller`'s view in a sheet over the window holding `view`.
static void OpenArcBeginSheet(void* view, NSViewController* controller, NSString* title) {
  NSWindow* parent = ((__bridge NSView*)view).window;
  if (!parent || parent.attachedSheet) {
    return;
  }
  NSWindow* sheet = [NSWindow windowWithContentViewController:controller];
  sheet.styleMask = NSWindowStyleMaskTitled;
  sheet.title = title;
  [parent beginSheet:sheet completionHandler:nil];
}

static void OpenArcEndSheet(NSViewController* controller) {
  NSWindow* sheet = controller.view.window;
  [sheet.sheetParent endSheet:sheet];
}

static int OpenArcMinuteOfDay(NSDate* date) {
  NSDateComponents* components = [NSCalendar.currentCalendar components:NSCalendarUnitHour | NSCalendarUnitMinute
                                                               fromDate:date];
  return (int)(components.hour * 60 + components.minute);
}

typedef void (*OpenArcWatchDone)(void* context, int choice, const char* condition, int frequency, int minute);

/// Notify Me's sheet (`BrowserPageWatchSheet`): what to look for on the page and how often, or the page's watch with
/// Stop Notifying.
@interface OpenArcPageWatchSheet : NSViewController <NSTextFieldDelegate>
@property(nonatomic) NSString* condition;
@property(nonatomic) int frequencyIndex;
@property(nonatomic) int minute;
@property(nonatomic) BOOL existing;
/// Apple Intelligence judges each change; without it the sheet says that any change is told.
@property(nonatomic) BOOL intelligence;
@property(nonatomic) OpenArcWatchDone done;
@property(nonatomic) void* context;
@property(nonatomic) NSTextField* conditionField;
@property(nonatomic) NSPopUpButton* frequency;
@property(nonatomic) NSDatePicker* timePicker;
@property(nonatomic) NSStackView* timeRow;
@property(nonatomic) NSTextField* schedule;
@property(nonatomic) OpenArcSheetButton* doneButton;
@property(nonatomic) BOOL finished;
@end

@implementation OpenArcPageWatchSheet

- (void)loadView {
  NSImageView* bell = OpenArcSymbolView(@"bell.badge", 30, NSFontWeightRegular);
  NSTextField* heading = OpenArcLabel(@"Notify Me", 17, NSFontWeightBold, NSColor.labelColor, NO);
  NSTextField* intro = OpenArcLabel(
      @"OpenArc checks this page while it runs and lets you know when it changes the way you describe.", 13,
      NSFontWeightRegular, NSColor.secondaryLabelColor, YES);
  NSTextField* question =
      OpenArcLabel(@"What should OpenArc look for?", 13, NSFontWeightSemibold, NSColor.labelColor, NO);
  self.conditionField = [[NSTextField alloc] init];
  self.conditionField.placeholderString = @"For example, the price drops below $60";
  self.conditionField.stringValue = self.condition ?: @"";
  self.conditionField.delegate = self;
  self.conditionField.accessibilityIdentifier = @"browser.page-watch.condition";

  self.frequency = [[NSPopUpButton alloc] initWithFrame:NSZeroRect pullsDown:NO];
  [self.frequency addItemsWithTitles:@[ @"Hourly", @"Every 6 Hours", @"Daily" ]];
  [self.frequency selectItemAtIndex:self.frequencyIndex];
  self.frequency.target = self;
  self.frequency.action = @selector(refresh);
  NSStackView* frequencyRow = OpenArcStack(
      @[ OpenArcLabel(@"Frequency", 13, NSFontWeightRegular, NSColor.labelColor, NO), [[NSView alloc] init],
         self.frequency ],
      NSUserInterfaceLayoutOrientationHorizontal, 8);
  self.timePicker = [[NSDatePicker alloc] init];
  self.timePicker.datePickerElements = NSDatePickerElementFlagHourMinute;
  self.timePicker.datePickerStyle = NSDatePickerStyleTextFieldAndStepper;
  self.timePicker.dateValue = [NSCalendar.currentCalendar dateBySettingHour:self.minute / 60
                                                                     minute:self.minute % 60
                                                                     second:0
                                                                     ofDate:NSDate.date
                                                                    options:0] ?: NSDate.date;
  self.timePicker.target = self;
  self.timePicker.action = @selector(refresh);
  self.timeRow = [[NSStackView alloc] init];
  for (NSView* view in @[ OpenArcLabel(@"Time", 13, NSFontWeightRegular, NSColor.labelColor, NO),
                          [[NSView alloc] init], self.timePicker ]) {
    [self.timeRow addArrangedSubview:view];
  }
  self.timeRow.orientation = NSUserInterfaceLayoutOrientationHorizontal;
  self.timeRow.spacing = 8;
  self.schedule = OpenArcLabel(@"", 11, NSFontWeightRegular, NSColor.secondaryLabelColor, NO);
  NSMutableArray<NSView*>* notes = [NSMutableArray array];
  if (!self.intelligence) {
    [notes addObject:OpenArcLabel(@"Without Apple Intelligence, OpenArc lets you know whenever the page's text "
                                  @"changes.",
                                  11, NSFontWeightRegular, NSColor.secondaryLabelColor, YES)];
  }

  __weak OpenArcPageWatchSheet* weakSelf = self;
  OpenArcSheetButton* cancel = [OpenArcSheetButton buttonWithTitle:@"Cancel"
                                                            action:^{
                                                              [weakSelf finish:0];
                                                            }];
  cancel.keyEquivalent = @"\e";
  self.doneButton = [OpenArcSheetButton buttonWithTitle:@"Done"
                                                 action:^{
                                                   [weakSelf finish:1];
                                                 }];
  self.doneButton.keyEquivalent = @"\r";
  NSMutableArray<NSView*>* buttons = [@[ [[NSView alloc] init], cancel, self.doneButton ] mutableCopy];
  if (self.existing) {
    [buttons insertObject:[OpenArcSheetButton buttonWithTitle:@"Stop Notifying"
                                                       action:^{
                                                         [weakSelf finish:2];
                                                       }]
                  atIndex:0];
  }
  NSStackView* buttonRow = OpenArcStack(buttons, NSUserInterfaceLayoutOrientationHorizontal, 8);

  NSMutableArray<NSView*>* views =
      [@[ bell, heading, intro, question, self.conditionField, frequencyRow, self.timeRow, self.schedule ] mutableCopy];
  [views addObjectsFromArray:notes];
  [views addObject:buttonRow];
  NSStackView* stack = OpenArcStack(views, NSUserInterfaceLayoutOrientationVertical, 10);
  [stack setCustomSpacing:4 afterView:heading];
  [stack setCustomSpacing:16 afterView:intro];
  [stack setCustomSpacing:6 afterView:question];
  [stack setCustomSpacing:16 afterView:self.schedule];
  stack.edgeInsets = NSEdgeInsetsMake(22, 22, 18, 22);
  for (NSView* view in [@[ intro, self.conditionField, frequencyRow, self.timeRow, self.schedule, buttonRow ]
           arrayByAddingObjectsFromArray:notes]) {
    view.translatesAutoresizingMaskIntoConstraints = NO;
    [view.widthAnchor constraintEqualToAnchor:stack.widthAnchor constant:-44].active = YES;
  }
  stack.translatesAutoresizingMaskIntoConstraints = NO;
  [stack.widthAnchor constraintEqualToConstant:380].active = YES;
  self.view = stack;
  [self refresh];
}

- (void)viewDidAppear {
  [super viewDidAppear];
  [self.view.window makeFirstResponder:self.conditionField];
}

- (void)controlTextDidChange:(NSNotification*)notification {
  [self refresh];
}

- (void)refresh {
  NSInteger frequency = MAX(self.frequency.indexOfSelectedItem, 0);
  self.timeRow.hidden = frequency != 2;
  if (frequency == 0) {
    self.schedule.stringValue = @"Checks about once an hour";
  } else if (frequency == 1) {
    self.schedule.stringValue = @"Checks about every 6 hours";
  } else {
    NSDateFormatter* formatter = [[NSDateFormatter alloc] init];
    formatter.locale = NSLocale.autoupdatingCurrentLocale;
    formatter.dateStyle = NSDateFormatterNoStyle;
    formatter.timeStyle = NSDateFormatterShortStyle;
    NSDateComponents* components = [[NSDateComponents alloc] init];
    int minute = OpenArcMinuteOfDay(self.timePicker.dateValue);
    components.hour = minute / 60;
    components.minute = minute % 60;
    NSDate* date = [NSCalendar.currentCalendar dateFromComponents:components] ?: NSDate.date;
    self.schedule.stringValue =
        [NSString stringWithFormat:@"Checks daily at about %@", [formatter stringFromDate:date]];
  }
  NSString* condition =
      [self.conditionField.stringValue stringByTrimmingCharactersInSet:NSCharacterSet.whitespaceAndNewlineCharacterSet];
  self.doneButton.enabled = condition.length > 0;
}

- (void)finish:(int)choice {
  if (self.finished) {
    return;
  }
  NSString* condition =
      [self.conditionField.stringValue stringByTrimmingCharactersInSet:NSCharacterSet.whitespaceAndNewlineCharacterSet];
  if (choice == 1 && !condition.length) {
    return;
  }
  self.finished = YES;
  self.done(self.context, choice, condition.UTF8String, (int)MAX(self.frequency.indexOfSelectedItem, 0),
            OpenArcMinuteOfDay(self.timePicker.dateValue));
  OpenArcEndSheet(self);
}

@end

/// Shows Notify Me's sheet over the window holding `view`. `done` gets 0 for Cancel, 1 for Done with the condition,
/// the frequency's index and the daily minute, or 2 for Stop Notifying; once, unless the window already shows a
/// sheet, when it gets nothing.
void oa_page_tools_watch_sheet(void* view, const char* condition, int frequency, int minute, bool existing,
                               bool intelligence, OpenArcWatchDone done, void* context) {
  OpenArcPageWatchSheet* controller = [[OpenArcPageWatchSheet alloc] initWithNibName:nil bundle:nil];
  controller.condition = [NSString stringWithUTF8String:condition];
  controller.frequencyIndex = frequency;
  controller.minute = minute;
  controller.existing = existing;
  controller.intelligence = intelligence;
  controller.done = done;
  controller.context = context;
  NSWindow* parent = ((__bridge NSView*)view).window;
  if (!parent || parent.attachedSheet) {
    done(context, -1, "", 0, 0);
    return;
  }
  OpenArcBeginSheet(view, controller, @"Notify Me");
}

/// A kind of Boost in the sheet: its symbol, name and what it is for, with an arrow; lit while the pointer is on it.
@interface OpenArcBoostIdeaRow : NSView
@property(nonatomic, copy) void (^onClick)(void);
@property(nonatomic) BOOL hovered;
@end

@implementation OpenArcBoostIdeaRow

- (instancetype)initWithSymbol:(NSString*)symbol title:(NSString*)title subtitle:(NSString*)subtitle {
  if ((self = [super initWithFrame:NSZeroRect])) {
    self.wantsLayer = YES;
    self.layer.cornerRadius = 10;
    NSImageView* icon = OpenArcSymbolView(symbol, 18, NSFontWeightMedium);
    NSTextField* name = OpenArcLabel(title, 13, NSFontWeightSemibold, NSColor.labelColor, NO);
    NSTextField* detail = OpenArcLabel(subtitle, 11, NSFontWeightRegular, NSColor.secondaryLabelColor, NO);
    NSImageView* arrow = [NSImageView imageViewWithImage:[NSImage imageWithSystemSymbolName:@"chevron.right"
                                                                   accessibilityDescription:nil] ?: [[NSImage alloc] init]];
    arrow.contentTintColor = NSColor.tertiaryLabelColor;
    NSStackView* text = OpenArcStack(@[ name, detail ], NSUserInterfaceLayoutOrientationVertical, 1);
    NSStackView* row = OpenArcStack(@[ icon, text, [[NSView alloc] init], arrow ],
                                    NSUserInterfaceLayoutOrientationHorizontal, 12);
    row.edgeInsets = NSEdgeInsetsMake(8, 10, 8, 10);
    [row setHuggingPriority:NSLayoutPriorityDefaultHigh forOrientation:NSLayoutConstraintOrientationVertical];
    [self addSubview:row];
    row.translatesAutoresizingMaskIntoConstraints = NO;
    [NSLayoutConstraint activateConstraints:@[
      [row.leadingAnchor constraintEqualToAnchor:self.leadingAnchor],
      [row.trailingAnchor constraintEqualToAnchor:self.trailingAnchor],
      [row.topAnchor constraintEqualToAnchor:self.topAnchor],
      [row.bottomAnchor constraintEqualToAnchor:self.bottomAnchor], [icon.widthAnchor constraintEqualToConstant:24]
    ]];
    self.accessibilityElement = YES;
    self.accessibilityRole = NSAccessibilityButtonRole;
    self.accessibilityLabel = title;
    [self addTrackingArea:[[NSTrackingArea alloc]
                              initWithRect:NSZeroRect
                                   options:NSTrackingMouseEnteredAndExited | NSTrackingActiveInKeyWindow |
                                           NSTrackingInVisibleRect
                                     owner:self
                                  userInfo:nil]];
  }
  return self;
}

- (NSView*)hitTest:(NSPoint)point {
  return NSPointInRect(point, self.frame) ? self : nil;
}

- (void)updateLayer {
  NSColor* fill = self.hovered ? NSColor.quaternaryLabelColor
                               : [NSColor.quaternaryLabelColor colorWithAlphaComponent:0.35];
  self.layer.backgroundColor = fill.CGColor;
}

- (BOOL)wantsUpdateLayer {
  return YES;
}

- (void)mouseEntered:(NSEvent*)event {
  self.hovered = YES;
  self.needsDisplay = YES;
}

- (void)mouseExited:(NSEvent*)event {
  self.hovered = NO;
  self.needsDisplay = YES;
}

- (void)mouseUp:(NSEvent*)event {
  if (NSPointInRect([self convertPoint:event.locationInWindow fromView:nil], self.bounds) && self.onClick) {
    self.onClick();
  }
}

- (void)mouseDown:(NSEvent*)event {
}

- (BOOL)accessibilityPerformPress {
  if (self.onClick) {
    self.onClick();
  }
  return YES;
}

@end

typedef void (*OpenArcBoostCreate)(void* context, const char* request, void* sheet);
typedef void (*OpenArcBoostRelease)(void* context);

/// New Boost from Description's sheet (`BrowserBoostDescriptionSheet`): kinds of Boosts to start from, then examples
/// and a field for the request. Create hands the request to the shell, which has Apple Intelligence write the Boost
/// while the sheet shows it working; without Apple Intelligence the sheet says why and Create stays unavailable.
@interface OpenArcBoostDescriptionSheet : NSViewController
@property(nonatomic) NSString* host;
/// Why Apple Intelligence cannot write the Boost, or nil when it can.
@property(nonatomic) NSString* unavailable;
@property(nonatomic) OpenArcBoostCreate create;
@property(nonatomic) OpenArcBoostRelease releaseContext;
@property(nonatomic) void* context;
@property(nonatomic) BOOL working;
@property(nonatomic) BOOL closed;
@property(nonatomic) NSStackView* stack;
@property(nonatomic) NSTextField* field;
@property(nonatomic) NSTextField* status;
@property(nonatomic) NSProgressIndicator* spinner;
@end

@implementation OpenArcBoostDescriptionSheet

static NSArray<NSArray*>* OpenArcBoostIdeas(void) {
  return @[
    @[
      @"gearshape.2", @"Boost Productivity", @"Streamline the way you read, research and refer to pages.", @[
        @"Show a reading time estimate at the top of articles", @"Add a button that copies a citation for the page",
        @"Show the word count of the text I select"
      ]
    ],
    @[
      @"scope", @"Improve Focus", @"Stay on task and hide what distracts.",
      @[ @"Hide the comments section", @"Hide sidebars and recommendations", @"Make the site grayscale" ]
    ],
    @[
      @"paintpalette", @"Get Creative", @"Give the site playful twists and touches.", @[
        @"Give every image rounded corners and a soft shadow", @"Set the text in a classic serif typeface",
        @"Give the site a soft pastel background"
      ]
    ],
    @[
      @"hammer", @"Design & Develop", @"Inspect, measure and adjust the page.", @[
        @"Outline every element to show the layout", @"Show each image's size in pixels over it",
        @"Label each heading with its level"
      ]
    ],
  ];
}

- (void)loadView {
  self.stack = [[NSStackView alloc] init];
  self.stack.orientation = NSUserInterfaceLayoutOrientationVertical;
  self.stack.alignment = NSLayoutAttributeLeading;
  self.stack.spacing = 10;
  self.stack.edgeInsets = NSEdgeInsetsMake(22, 22, 18, 22);
  self.stack.translatesAutoresizingMaskIntoConstraints = NO;
  [self.stack.widthAnchor constraintEqualToConstant:400].active = YES;
  self.field = [[NSTextField alloc] init];
  self.field.placeholderString = @"Describe something else…";
  self.field.accessibilityIdentifier = @"browser.boost-description.field";
  self.status = OpenArcLabel(@"", 12, NSFontWeightRegular, NSColor.secondaryLabelColor, YES);
  self.spinner = [[NSProgressIndicator alloc] init];
  self.spinner.style = NSProgressIndicatorStyleSpinning;
  self.spinner.controlSize = NSControlSizeSmall;
  self.view = self.stack;
  [self showIdeas];
}

- (void)fill:(NSArray<NSView*>*)views {
  for (NSView* view in self.stack.arrangedSubviews) {
    [self.stack removeArrangedSubview:view];
    [view removeFromSuperview];
  }
  for (NSView* view in views) {
    [self.stack addArrangedSubview:view];
    view.translatesAutoresizingMaskIntoConstraints = NO;
    [view.widthAnchor constraintEqualToAnchor:self.stack.widthAnchor constant:-44].active = YES;
  }
  // Each step has its own height: the sheet follows it.
  [self.stack layoutSubtreeIfNeeded];
  [self.view.window setContentSize:self.stack.fittingSize];
}

- (NSArray<NSView*>*)headerWithTitle:(NSString*)title detail:(NSString*)detail symbol:(NSString*)symbol {
  return @[
    OpenArcSymbolView(symbol, 26, NSFontWeightRegular), OpenArcLabel(title, 17, NSFontWeightBold, NSColor.labelColor, NO),
    OpenArcLabel(detail, 13, NSFontWeightRegular, NSColor.secondaryLabelColor, YES)
  ];
}

- (void)showIdeas {
  NSMutableArray<NSView*>* views = [[self
      headerWithTitle:@"Describe a Boost"
               detail:[NSString stringWithFormat:@"Tell OpenArc how %@ should look or work, and Apple Intelligence "
                                                 @"writes a Boost for it.",
                                                 self.host]
               symbol:@"wand.and.stars"] mutableCopy];
  __weak OpenArcBoostDescriptionSheet* weakSelf = self;
  for (NSArray* idea in OpenArcBoostIdeas()) {
    OpenArcBoostIdeaRow* row = [[OpenArcBoostIdeaRow alloc] initWithSymbol:idea[0] title:idea[1] subtitle:idea[2]];
    row.onClick = ^{
      [weakSelf showIdea:idea];
    };
    [views addObject:row];
  }
  [views addObjectsFromArray:@[ self.field, self.status, [self buttonsWithBack:NO] ]];
  [self fill:views];
  self.status.hidden = YES;
  if (self.unavailable) {
    self.status.stringValue = self.unavailable;
    self.status.hidden = NO;
  }
}

- (void)showIdea:(NSArray*)idea {
  NSMutableArray<NSView*>* views = [[self headerWithTitle:idea[1] detail:idea[2] symbol:idea[0]] mutableCopy];
  __weak OpenArcBoostDescriptionSheet* weakSelf = self;
  for (NSString* example in idea[3]) {
    OpenArcSheetButton* button = [OpenArcSheetButton buttonWithTitle:example
                                                              action:^{
                                                                weakSelf.field.stringValue = example;
                                                              }];
    button.bezelStyle = NSBezelStyleRecessed;
    button.alignment = NSTextAlignmentLeft;
    [views addObject:button];
  }
  [views addObjectsFromArray:@[ self.field, self.status, [self buttonsWithBack:YES] ]];
  [self fill:views];
  self.status.hidden = YES;
  [self.view.window makeFirstResponder:self.field];
}

- (NSView*)buttonsWithBack:(BOOL)back {
  __weak OpenArcBoostDescriptionSheet* weakSelf = self;
  OpenArcSheetButton* cancel = [OpenArcSheetButton buttonWithTitle:@"Cancel"
                                                            action:^{
                                                              [weakSelf close];
                                                            }];
  cancel.keyEquivalent = @"\e";
  OpenArcSheetButton* create = [OpenArcSheetButton buttonWithTitle:@"Create"
                                                            action:^{
                                                              [weakSelf createBoost];
                                                            }];
  create.keyEquivalent = @"\r";
  create.enabled = self.unavailable == nil;
  NSMutableArray<NSView*>* views = [@[ self.spinner, [[NSView alloc] init], cancel, create ] mutableCopy];
  if (back) {
    [views insertObject:[OpenArcSheetButton buttonWithTitle:@"Back"
                                                     action:^{
                                                       [weakSelf showIdeas];
                                                     }]
                atIndex:0];
  }
  self.spinner.hidden = YES;
  return OpenArcStack(views, NSUserInterfaceLayoutOrientationHorizontal, 8);
}

- (void)createBoost {
  NSString* request =
      [self.field.stringValue stringByTrimmingCharactersInSet:NSCharacterSet.whitespaceAndNewlineCharacterSet];
  if (!request.length || self.working || self.unavailable) {
    [self.view.window makeFirstResponder:self.field];
    return;
  }
  self.working = YES;
  self.spinner.hidden = NO;
  [self.spinner startAnimation:nil];
  self.status.stringValue = @"Writing the Boost…";
  self.status.hidden = NO;
  self.create(self.context, request.UTF8String, (__bridge_retained void*)self);
}

/// The shell's answer to Create: nil closes the sheet, anything else shows why there is no Boost.
- (void)finishWithError:(NSString*)error {
  self.working = NO;
  [self.spinner stopAnimation:nil];
  self.spinner.hidden = YES;
  if (error) {
    self.status.stringValue = error;
    self.status.hidden = NO;
  } else {
    [self close];
  }
}

- (void)close {
  if (self.closed) {
    return;
  }
  self.closed = YES;
  OpenArcEndSheet(self);
  self.releaseContext(self.context);
}

@end

/// Shows New Boost from Description's sheet for `host` over the window holding `view`; `unavailable` (NULL when
/// Apple Intelligence can write the Boost) says why it cannot. Create calls `create` with the request and the sheet,
/// which `oa_page_tools_boost_description_finish` answers once; `context` goes back through `release` once, when the
/// sheet closes or does not open.
void oa_page_tools_boost_description_sheet(void* view, const char* host, const char* unavailable,
                                           OpenArcBoostCreate create, OpenArcBoostRelease release, void* context) {
  OpenArcBoostDescriptionSheet* controller = [[OpenArcBoostDescriptionSheet alloc] initWithNibName:nil bundle:nil];
  controller.host = [NSString stringWithUTF8String:host];
  controller.unavailable = unavailable ? [NSString stringWithUTF8String:unavailable] : nil;
  controller.create = create;
  controller.releaseContext = release;
  controller.context = context;
  NSWindow* parent = ((__bridge NSView*)view).window;
  if (!parent || parent.attachedSheet) {
    release(context);
    return;
  }
  OpenArcBeginSheet(view, controller, @"Describe a Boost");
}

/// Answers a Create of the sheet: `error` NULL closes it, or says why there is no Boost. True when the sheet was
/// still open, so the Boost is wanted.
bool oa_page_tools_boost_description_finish(void* sheet, const char* error) {
  OpenArcBoostDescriptionSheet* controller = (__bridge_transfer OpenArcBoostDescriptionSheet*)sheet;
  if (controller.closed) {
    return false;
  }
  [controller finishWithError:error ? [NSString stringWithUTF8String:error] : nil];
  return true;
}

// MARK: - Dragging the page's link

/// Dragging the address out of the address row (`BrowserPageLinkDrag`): the page's link, with its title, goes
/// wherever it is dropped, as a link in Messages or Mail, a `.webloc` on the desktop, or a tab in another window.
@interface OpenArcPageLinkDrag : NSObject <NSDraggingSource>
@end

@implementation OpenArcPageLinkDrag

- (NSDragOperation)draggingSession:(NSDraggingSession*)session
    sourceOperationMaskForDraggingContext:(NSDraggingContext)context {
  return NSDragOperationCopy | NSDragOperationLink;
}

@end

/// A downloaded file dragged out of the downloads tray or the Library (`BrowserDownloadFileDrag`): wherever it lands
/// gets a copy, made off the main thread; the file stays in the download folder. The file's address goes along for
/// apps that take a file where it is.
@interface OpenArcFilePromiseProvider : NSFilePromiseProvider
@end

@implementation OpenArcFilePromiseProvider

- (NSArray<NSPasteboardType>*)writableTypesForPasteboard:(NSPasteboard*)pasteboard {
  return [[super writableTypesForPasteboard:pasteboard] arrayByAddingObject:NSPasteboardTypeFileURL];
}

- (id)pasteboardPropertyListForType:(NSPasteboardType)type {
  if ([type isEqualToString:NSPasteboardTypeFileURL]) {
    return ((NSURL*)self.userInfo).absoluteString;
  }
  return [super pasteboardPropertyListForType:type];
}

@end

@interface OpenArcFileDrag : NSObject <NSDraggingSource, NSFilePromiseProviderDelegate>
@property(nonatomic, strong) NSOperationQueue* queue;
@end

@implementation OpenArcFileDrag

- (NSDragOperation)draggingSession:(NSDraggingSession*)session
    sourceOperationMaskForDraggingContext:(NSDraggingContext)context {
  return NSDragOperationCopy;
}

- (NSString*)filePromiseProvider:(NSFilePromiseProvider*)provider fileNameForType:(NSString*)fileType {
  return ((NSURL*)provider.userInfo).lastPathComponent;
}

- (void)filePromiseProvider:(NSFilePromiseProvider*)provider
          writePromiseToURL:(NSURL*)destination
          completionHandler:(void (^)(NSError* _Nullable))completionHandler {
  NSError* error = nil;
  [NSFileManager.defaultManager copyItemAtURL:(NSURL*)provider.userInfo toURL:destination error:&error];
  completionHandler(error);
}

- (NSOperationQueue*)operationQueueForFilePromiseProvider:(NSFilePromiseProvider*)provider {
  return self.queue;
}

@end

/// Starts dragging the file at `path` out of the window holding `view`, with the event being handled (a drag of the
/// pointer); its picture is `png` (the row's thumbnail), or the file's icon, `side` points a side. False when there is
/// no such event or file.
bool oa_page_tools_begin_file_drag(void* view, const char* path, const uint8_t* png, size_t length, double side) {
  @autoreleasepool {
    static OpenArcFileDrag* source;
    if (!source) {
      source = [[OpenArcFileDrag alloc] init];
      source.queue = [[NSOperationQueue alloc] init];
      source.queue.qualityOfService = NSQualityOfServiceUserInitiated;
    }
    NSView* content = ((__bridge NSView*)view).window.contentView;
    NSEvent* event = NSApp.currentEvent;
    NSString* file = [NSString stringWithUTF8String:path];
    if (!content || !event || ![NSFileManager.defaultManager fileExistsAtPath:file] ||
        (event.type != NSEventTypeLeftMouseDragged && event.type != NSEventTypeLeftMouseDown)) {
      return false;
    }
    NSURL* url = [NSURL fileURLWithPath:file];
    UTType* type = [UTType typeWithFilenameExtension:url.pathExtension] ?: UTTypeData;
    OpenArcFilePromiseProvider* provider = [[OpenArcFilePromiseProvider alloc] initWithFileType:type.identifier
                                                                                        delegate:source];
    provider.userInfo = url;
    NSImage* image = png ? [[NSImage alloc] initWithData:[NSData dataWithBytes:png length:length]] : nil;
    image = image ?: [NSWorkspace.sharedWorkspace iconForFile:file];
    NSDraggingItem* dragging = [[NSDraggingItem alloc] initWithPasteboardWriter:provider];
    NSPoint point = [content convertPoint:event.locationInWindow fromView:nil];
    [dragging setDraggingFrame:NSMakeRect(point.x - side / 2, point.y - side / 2, side, side) contents:image];
    NSDraggingSession* session = [content beginDraggingSessionWithItems:@[ dragging ] event:event source:source];
    session.animatesToStartingPositionsOnCancelOrFail = YES;
    return true;
  }
}

/// Holding Shift-Command and dragging over the page captures that part (`installCaptureDragMonitor`): the window's
/// left button events go to `callback` before the page sees them. A press with exactly Shift-Command is asked about
/// (kind 0, answered with whether to take it); once the pointer has moved 4 pt the drag begins at the press (kind 1),
/// moves (kind 2) and ends (kind 3), each at a point in the window from its top left. A press that never moved goes to
/// the page after all.
typedef bool (*OpenArcCaptureDragCallback)(void* context, int kind, double x, double y);

void oa_page_tools_watch_capture_drag(void* view, OpenArcCaptureDragCallback callback, void* context) {
  NSWindow* window = ((__bridge NSView*)view).window;
  if (!window) {
    return;
  }
  __weak NSWindow* weakWindow = window;
  __block NSEvent* start = nil;
  __block BOOL dragging = NO;
  NSEventMask mask = NSEventMaskLeftMouseDown | NSEventMaskLeftMouseDragged | NSEventMaskLeftMouseUp;
  [NSEvent addLocalMonitorForEventsMatchingMask:mask
                                        handler:^NSEvent*(NSEvent* event) {
                                          NSWindow* watched = weakWindow;
                                          if (!watched || event.window != watched) {
                                            return event;
                                          }
                                          NSView* content = watched.contentView;
                                          NSPoint point = [content convertPoint:event.locationInWindow fromView:nil];
                                          double x = point.x;
                                          double y = content.isFlipped ? point.y : NSHeight(content.bounds) - point.y;
                                          switch (event.type) {
                                            case NSEventTypeLeftMouseDown: {
                                              dragging = NO;
                                              NSEventModifierFlags keys =
                                                  event.modifierFlags &
                                                  (NSEventModifierFlagCommand | NSEventModifierFlagShift |
                                                   NSEventModifierFlagOption | NSEventModifierFlagControl);
                                              if (keys == (NSEventModifierFlagCommand | NSEventModifierFlagShift) &&
                                                  callback(context, 0, x, y)) {
                                                start = event;
                                                return nil;
                                              }
                                              start = nil;
                                              return event;
                                            }
                                            case NSEventTypeLeftMouseDragged: {
                                              if (!start) {
                                                return event;
                                              }
                                              if (!dragging) {
                                                NSPoint from = start.locationInWindow;
                                                NSPoint to = event.locationInWindow;
                                                if (hypot(to.x - from.x, to.y - from.y) < 4) {
                                                  return nil;
                                                }
                                                NSPoint begin = [content convertPoint:from fromView:nil];
                                                double beginY =
                                                    content.isFlipped ? begin.y : NSHeight(content.bounds) - begin.y;
                                                dragging = YES;
                                                callback(context, 1, begin.x, beginY);
                                              }
                                              callback(context, 2, x, y);
                                              return nil;
                                            }
                                            case NSEventTypeLeftMouseUp: {
                                              if (!start) {
                                                return event;
                                              }
                                              NSEvent* pressed = start;
                                              start = nil;
                                              if (dragging) {
                                                dragging = NO;
                                                callback(context, 3, x, y);
                                                return nil;
                                              }
                                              // Only a click: it was the page's after all.
                                              [watched sendEvent:pressed];
                                              return event;
                                            }
                                            default:
                                              return event;
                                          }
                                        }];
}

/// "Allow window dragging from the top of websites" (`BrowserPageTopWindowDrag`): a press without keys on a page, in
/// the strip `callback` takes (asked with a point in the window from its top left), waits until the pointer moves 3 pt,
/// which moves the window from the press, or the button comes up, which hands the page the press and then the release.
typedef bool (*OpenArcPageTopCallback)(void* context, double x, double y);

void oa_page_tools_watch_page_top_drag(void* view, OpenArcPageTopCallback callback, void* context) {
  NSView* gpuiView = (__bridge NSView*)view;
  NSWindow* window = gpuiView.window;
  if (!window) {
    return;
  }
  __weak NSWindow* weakWindow = window;
  __weak NSView* weakView = gpuiView;
  __block NSEvent* pending = nil;
  __block BOOL replaying = NO;
  NSEventMask mask = NSEventMaskLeftMouseDown | NSEventMaskLeftMouseDragged | NSEventMaskLeftMouseUp;
  [NSEvent addLocalMonitorForEventsMatchingMask:mask
                                        handler:^NSEvent*(NSEvent* event) {
                                          NSWindow* watched = weakWindow;
                                          if (replaying || !watched || event.window != watched) {
                                            return event;
                                          }
                                          switch (event.type) {
                                            case NSEventTypeLeftMouseDown: {
                                              pending = nil;
                                              NSEventModifierFlags keys =
                                                  event.modifierFlags &
                                                  (NSEventModifierFlagCommand | NSEventModifierFlagShift |
                                                   NSEventModifierFlagOption | NSEventModifierFlagControl);
                                              if (event.clickCount != 1 || keys) {
                                                return event;
                                              }
                                              NSView* content = watched.contentView;
                                              NSPoint point = [content convertPoint:event.locationInWindow
                                                                           fromView:nil];
                                              double y =
                                                  content.isFlipped ? point.y : NSHeight(content.bounds) - point.y;
                                              // Only a press a page itself would take: the pages lie under GPUI's
                                              // view, which answers for what it draws over them.
                                              NSView* frame = content.superview ?: content;
                                              NSPoint at = frame.superview ? [frame.superview
                                                                                 convertPoint:event.locationInWindow
                                                                                     fromView:nil]
                                                                           : event.locationInWindow;
                                              NSView* hit = [frame hitTest:at];
                                              NSView* gpui = weakView;
                                              if (!hit || hit == content || hit == gpui || ![hit isDescendantOf:content] ||
                                                  [hit isDescendantOf:gpui] || !callback(context, point.x, y)) {
                                                return event;
                                              }
                                              pending = event;
                                              return nil;
                                            }
                                            case NSEventTypeLeftMouseDragged: {
                                              if (!pending) {
                                                return event;
                                              }
                                              NSPoint from = pending.locationInWindow;
                                              NSPoint to = event.locationInWindow;
                                              if (hypot(to.x - from.x, to.y - from.y) <= 3) {
                                                return nil;
                                              }
                                              NSEvent* press = pending;
                                              pending = nil;
                                              [watched performWindowDragWithEvent:press];
                                              return nil;
                                            }
                                            case NSEventTypeLeftMouseUp: {
                                              if (!pending) {
                                                return event;
                                              }
                                              // Only a click: the page's after all.
                                              NSEvent* press = pending;
                                              pending = nil;
                                              replaying = YES;
                                              [watched sendEvent:press];
                                              replaying = NO;
                                              return event;
                                            }
                                            default:
                                              return event;
                                          }
                                        }];
}

/// A capsule with the page's icon and title, as links show while dragged.
static NSImage* OpenArcLinkDragImage(NSString* title, NSImage* favicon) {
  NSFont* font = [NSFont systemFontOfSize:13 weight:NSFontWeightMedium];
  NSString* text = title.length > 60 ? [title substringToIndex:60] : title;
  NSDictionary* attributes = @{NSFontAttributeName : font, NSForegroundColorAttributeName : NSColor.labelColor};
  CGFloat textWidth = ceil([text sizeWithAttributes:attributes].width);
  NSSize size = NSMakeSize(MIN(textWidth, 320) + 44, 28);
  return [NSImage imageWithSize:size
                        flipped:NO
                 drawingHandler:^BOOL(NSRect rect) {
                   NSBezierPath* capsule = [NSBezierPath bezierPathWithRoundedRect:NSInsetRect(rect, 0.5, 0.5)
                                                                           xRadius:14
                                                                           yRadius:14];
                   [[NSColor.windowBackgroundColor colorWithAlphaComponent:0.95] setFill];
                   [capsule fill];
                   [NSColor.separatorColor setStroke];
                   [capsule stroke];
                   NSImage* icon = favicon ?: [NSImage imageWithSystemSymbolName:@"globe" accessibilityDescription:nil];
                   [icon drawInRect:NSMakeRect(10, 6, 16, 16)];
                   [text drawWithRect:NSMakeRect(32, 7, rect.size.width - 42, 16)
                              options:NSStringDrawingUsesLineFragmentOrigin | NSStringDrawingTruncatesLastVisibleLine
                           attributes:attributes];
                   return YES;
                 }];
}

/// Starts dragging `url` with `title` from the window holding `view`, with the event being handled (a drag of the
/// pointer); `png` is the page's icon, or NULL. False when there is no such event or address.
bool oa_page_tools_begin_link_drag(void* view, const char* url, const char* title, const uint8_t* png, size_t length) {
  @autoreleasepool {
    static OpenArcPageLinkDrag* source;
    if (!source) {
      source = [[OpenArcPageLinkDrag alloc] init];
    }
    NSView* content = ((__bridge NSView*)view).window.contentView;
    NSEvent* event = NSApp.currentEvent;
    NSURL* address = [NSURL URLWithString:[NSString stringWithUTF8String:url]];
    if (!content || !event || !address.scheme ||
        (event.type != NSEventTypeLeftMouseDragged && event.type != NSEventTypeLeftMouseDown)) {
      return false;
    }
    NSString* name = [NSString stringWithUTF8String:title];
    NSPasteboardItem* item = [[NSPasteboardItem alloc] init];
    [item setString:address.absoluteString forType:NSPasteboardTypeURL];
    [item setString:address.absoluteString forType:NSPasteboardTypeString];
    [item setString:name forType:@"public.url-name"];
    NSImage* favicon = png ? [[NSImage alloc] initWithData:[NSData dataWithBytes:png length:length]] : nil;
    NSImage* image = OpenArcLinkDragImage(name.length ? name : (address.host ?: address.absoluteString), favicon);
    NSDraggingItem* dragging = [[NSDraggingItem alloc] initWithPasteboardWriter:item];
    NSPoint point = [content convertPoint:event.locationInWindow fromView:nil];
    [dragging setDraggingFrame:NSMakeRect(point.x - 12, point.y - image.size.height / 2, image.size.width,
                                          image.size.height)
                      contents:image];
    NSDraggingSession* session = [content beginDraggingSessionWithItems:@[ dragging ] event:event source:source];
    session.animatesToStartingPositionsOnCancelOrFail = YES;
    return true;
  }
}
