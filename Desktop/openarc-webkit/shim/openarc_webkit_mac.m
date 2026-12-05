// WebKit pages for the GPUI shell on macOS: one WKWebView per page, filling the shell's page container. Every function
// runs on the main thread. The events mirror the CEF layer's (Desktop/openarc-cef/shim/openarc_cef.h).

#import <Cocoa/Cocoa.h>
#import <WebKit/WebKit.h>

#include <stdint.h>

typedef uint64_t oa_page_id;

typedef struct oa_webkit_callbacks {
  void* context;
  void (*page_created)(void* context, oa_page_id page);
  void (*address_changed)(void* context, oa_page_id page, const char* url);
  void (*title_changed)(void* context, oa_page_id page, const char* title);
  void (*loading_changed)(void* context, oa_page_id page, bool loading, bool can_go_back, bool can_go_forward);
  void (*open_requested)(void* context, oa_page_id opener, const char* url, bool foreground);
  void (*page_closed)(void* context, oa_page_id page);
} oa_webkit_callbacks;

static oa_webkit_callbacks g_callbacks;
static oa_page_id g_next_page = 1;
static NSMutableDictionary<NSNumber*, WKWebView*>* g_pages;
static NSMutableDictionary<NSNumber*, id>* g_observers;

static const char* Text(NSString* text) {
  return text.UTF8String ?: "";
}

/// Reports one page's changes, and keeps new windows to the shell.
@interface OpenArcShellWebKitObserver : NSObject <WKUIDelegate, WKNavigationDelegate>
@property(nonatomic) oa_page_id pageID;
@end

@implementation OpenArcShellWebKitObserver

- (void)observeValueForKeyPath:(NSString*)keyPath
                      ofObject:(id)object
                        change:(NSDictionary<NSKeyValueChangeKey, id>*)change
                       context:(void*)context {
  WKWebView* webView = object;
  if ([keyPath isEqualToString:@"title"]) {
    if (g_callbacks.title_changed) {
      g_callbacks.title_changed(g_callbacks.context, self.pageID, Text(webView.title));
    }
  } else if ([keyPath isEqualToString:@"URL"]) {
    if (g_callbacks.address_changed && webView.URL) {
      g_callbacks.address_changed(g_callbacks.context, self.pageID, Text(webView.URL.absoluteString));
    }
  } else if (g_callbacks.loading_changed) {
    g_callbacks.loading_changed(g_callbacks.context, self.pageID, webView.isLoading, webView.canGoBack,
                                webView.canGoForward);
  }
}

// A link or script asking for a new window opens a tab of the shell's; the page itself opens nothing.
- (WKWebView*)webView:(WKWebView*)webView
    createWebViewWithConfiguration:(WKWebViewConfiguration*)configuration
               forNavigationAction:(WKNavigationAction*)navigationAction
                    windowFeatures:(WKWindowFeatures*)windowFeatures {
  NSURL* url = navigationAction.request.URL;
  if (g_callbacks.open_requested && url) {
    g_callbacks.open_requested(g_callbacks.context, self.pageID, Text(url.absoluteString), true);
  }
  return nil;
}

@end

static NSArray<NSString*>* ObservedKeys(void) {
  return @[ @"title", @"URL", @"loading", @"canGoBack", @"canGoForward" ];
}

void oa_webkit_set_callbacks(const oa_webkit_callbacks* callbacks) {
  g_callbacks = *callbacks;
}

oa_page_id oa_webkit_page_create(void* parent, const char* url, bool hidden) {
  NSView* container = (__bridge NSView*)parent;
  if (!container) {
    return 0;
  }
  if (!g_pages) {
    g_pages = [NSMutableDictionary dictionary];
    g_observers = [NSMutableDictionary dictionary];
  }
  const oa_page_id page = g_next_page++;
  WKWebViewConfiguration* configuration = [[WKWebViewConfiguration alloc] init];
  configuration.websiteDataStore = [WKWebsiteDataStore defaultDataStore];
  WKWebView* webView = [[WKWebView alloc] initWithFrame:container.bounds configuration:configuration];
  webView.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
  webView.allowsBackForwardNavigationGestures = YES;
  webView.hidden = hidden;
  OpenArcShellWebKitObserver* observer = [[OpenArcShellWebKitObserver alloc] init];
  observer.pageID = page;
  webView.UIDelegate = observer;
  webView.navigationDelegate = observer;
  for (NSString* key in ObservedKeys()) {
    [webView addObserver:observer forKeyPath:key options:0 context:NULL];
  }
  [container addSubview:webView];
  g_pages[@(page)] = webView;
  g_observers[@(page)] = observer;
  NSString* address = [NSString stringWithUTF8String:url ?: ""];
  NSURL* target = address.length ? [NSURL URLWithString:address] : nil;
  if (target) {
    [webView loadRequest:[NSURLRequest requestWithURL:target]];
  }
  // Reported once the shell's call returned, as CEF reports a page it made.
  dispatch_async(dispatch_get_main_queue(), ^{
    if (g_pages[@(page)] && g_callbacks.page_created) {
      g_callbacks.page_created(g_callbacks.context, page);
    }
  });
  return page;
}

void oa_webkit_page_load(oa_page_id page, const char* url) {
  NSURL* target = [NSURL URLWithString:[NSString stringWithUTF8String:url ?: ""]];
  if (target) {
    [g_pages[@(page)] loadRequest:[NSURLRequest requestWithURL:target]];
  }
}

void oa_webkit_page_command(oa_page_id page, int command) {
  WKWebView* webView = g_pages[@(page)];
  switch (command) {
    case 0:
      [webView goBack];
      break;
    case 1:
      [webView goForward];
      break;
    case 2:
      [webView reload];
      break;
    case 3:
      [webView stopLoading];
      break;
  }
}

void oa_webkit_page_set_hidden(oa_page_id page, bool hidden) {
  g_pages[@(page)].hidden = hidden;
}

void oa_webkit_page_set_focus(oa_page_id page, bool focus) {
  WKWebView* webView = g_pages[@(page)];
  if (focus && webView.window) {
    [webView.window makeFirstResponder:webView];
  }
}

void oa_webkit_page_close(oa_page_id page) {
  WKWebView* webView = g_pages[@(page)];
  id observer = g_observers[@(page)];
  if (!webView) {
    return;
  }
  for (NSString* key in ObservedKeys()) {
    [webView removeObserver:observer forKeyPath:key];
  }
  [webView stopLoading];
  [webView removeFromSuperview];
  [g_pages removeObjectForKey:@(page)];
  [g_observers removeObjectForKey:@(page)];
  dispatch_async(dispatch_get_main_queue(), ^{
    if (g_callbacks.page_closed) {
      g_callbacks.page_closed(g_callbacks.context, page);
    }
  });
}
