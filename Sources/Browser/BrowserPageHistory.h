#ifndef OPENARC_BROWSER_PAGE_HISTORY_H_
#define OPENARC_BROWSER_PAGE_HISTORY_H_

#import "Browser/ChromeEngine/BrowserChromeEngine.h"

NS_ASSUME_NONNULL_BEGIN

// A helper page can commit about:blank before loading its first document. Only hide that first
// entry, even if the user has since visited other pages and returned to this document.
static inline BOOL BrowserPageHasBlankPredecessor(id<BrowserPeerPage> page) {
  if (page.currentNavigationIndex != 1) {
    return NO;
  }
  NSArray<NSDictionary<NSString *, NSString *> *> *entries = page.navigationEntries;
  return entries.count > 1 && [entries.firstObject[@"url"] isEqualToString:@"about:blank"];
}

static inline BOOL PeerPageCanGoBack(id<BrowserPeerPage> _Nullable page) {
  return page.canGoBack && !BrowserPageHasBlankPredecessor(page);
}

// Chrome owns the enabled state of engine items. Supply a disabled application item in place of
// Back only for the hidden entry. Keep the localized title, order and all other engine commands.
static inline NSArray<NSDictionary<NSString *, id> *> *BrowserPageMenuForHistory(
    id<BrowserPeerPage> page, NSArray<NSDictionary<NSString *, id> *> *items) {
  if (!page.canGoBack || !BrowserPageHasBlankPredecessor(page)) {
    return items;
  }
  for (NSUInteger index = 0; index < items.count; ++index) {
    NSDictionary *item = items[index];
    if ([item isKindOfClass:NSDictionary.class] && [item[@"key"] isEqual:@"chrome:back"]) {
      NSMutableArray *menu = [items mutableCopy];
      menu[index] = @{@"command" : @"", @"title" : item[@"title"] ?: @"", @"enabled" : @NO};
      return menu;
    }
  }
  return items;
}

NS_ASSUME_NONNULL_END

#endif  // OPENARC_BROWSER_PAGE_HISTORY_H_
