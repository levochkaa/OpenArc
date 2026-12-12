#ifndef OPENARC_BROWSER_DOWNLOAD_VIEWER_CHROME_PAGE_H_
#define OPENARC_BROWSER_DOWNLOAD_VIEWER_CHROME_PAGE_H_

#import <AppKit/AppKit.h>

NS_ASSUME_NONNULL_BEGIN

/// The file viewer's page on the Chrome engine (BrowserDownloadViewer): an off-the-record page, so it keeps no data
/// and runs no extension, that shows one downloaded file and nothing else. A link the file follows goes to
/// `onOpenLink` instead, pages it would open close, and a download it would start stops.
@interface BrowserDownloadViewerChromePage : NSObject
/// A page showing `fileURL`; nil when the Chrome engine is not loaded.
+ (nullable instancetype)pageWithFileURL:(NSURL *)fileURL;
@property(nonatomic, readonly) NSView *view;
/// Escape or Command-W in the page.
@property(nonatomic, copy, nullable) void (^onClose)(void);
/// Command-[ and Command-] in the page: -1 for the previous file, 1 for the next.
@property(nonatomic, copy, nullable) void (^onStep)(NSInteger offset);
/// A web address the file followed, to open as a tab.
@property(nonatomic, copy, nullable) void (^onOpenLink)(NSString *urlString);
- (void)showFileURL:(NSURL *)fileURL;
- (void)focus;
- (void)close;
@end

NS_ASSUME_NONNULL_END

#endif  // OPENARC_BROWSER_DOWNLOAD_VIEWER_CHROME_PAGE_H_
