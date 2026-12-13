#import "Browser/BrowserPageHistory.h"

#include <cassert>

// Only the history selectors of BrowserPeerPage. No NSApplication or engine is needed.
@interface HistoryPage : NSObject
@property(nonatomic) BOOL canGoBack;
@property(nonatomic) NSInteger currentNavigationIndex;
@property(nonatomic, copy) NSArray<NSDictionary<NSString *, NSString *> *> *navigationEntries;
@end

@implementation HistoryPage
@end

int main() {
  @autoreleasepool {
    HistoryPage *stub = [HistoryPage new];
    id<BrowserPeerPage> page = (id<BrowserPeerPage>)stub;
    NSDictionary *blank = @{@"url" : @"about:blank"};
    NSDictionary *first = @{@"url" : @"https://first.test/"};
    NSDictionary *second = @{@"url" : @"https://second.test/"};
    NSDictionary *back = @{@"key" : @"chrome:back", @"title" : @"Zurück"};
    NSDictionary *disabled = @{@"command" : @"", @"title" : @"Zurück", @"enabled" : @NO};
    NSDictionary *forward = @{@"key" : @"chrome:forward"};
    NSDictionary *other = @{@"command" : @"test", @"title" : @"Other"};
    NSArray *items = @[ other, back, forward ];
    NSArray *dimmed = @[ other, disabled, forward ];

    stub.navigationEntries = @[ first ];
    assert(!PeerPageCanGoBack(nil));
    assert(!PeerPageCanGoBack(page));
    assert([BrowserPageMenuForHistory(page, items) isEqual:items]);

    stub.canGoBack = YES;
    stub.currentNavigationIndex = 1;
    stub.navigationEntries = @[ blank, first ];
    assert(!PeerPageCanGoBack(page));
    assert([BrowserPageMenuForHistory(page, items) isEqual:dimmed]);
    assert(([items isEqual:@[ other, back, forward ]]));
    assert(([BrowserPageMenuForHistory(page, @[ forward ]) isEqual:@[ forward ]]));

    stub.navigationEntries = @[ blank, first, second ];
    stub.currentNavigationIndex = 2;
    assert(PeerPageCanGoBack(page));
    assert([BrowserPageMenuForHistory(page, items) isEqual:items]);
    // Go back once, leaving the second document in forward history.
    stub.currentNavigationIndex = 1;
    assert(!PeerPageCanGoBack(page));
    assert([BrowserPageMenuForHistory(page, items) isEqual:dimmed]);

    stub.navigationEntries = @[ first, second ];
    assert(PeerPageCanGoBack(page));
    assert([BrowserPageMenuForHistory(page, items) isEqual:items]);
  }
}
