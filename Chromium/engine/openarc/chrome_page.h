// OpenArc's pages on Chrome's framework: OpenArcChromePage (BrowserChromeEngine.h's BrowserChromePage) and the
// pieces of Chrome it rides on. Based on Cra's engine bridge (https://github.com/VictorKildahl/cra, MIT License).
#ifndef OPENARC_CHROME_PAGE_H_
#define OPENARC_CHROME_PAGE_H_

#import "openarc/BrowserChromeEngine.h"

#include <string>

namespace content {
class BrowserContext;
class RenderFrameHost;
class WebContents;
}

// Exported from the framework (framework.exports): the app looks the class up by name.
__attribute__((visibility("default")))
@interface OpenArcChromePage : NSObject <BrowserChromePage>
@property(nonatomic, weak) id<BrowserChromePageDelegate> delegate;
@property(nonatomic) BOOL inPageFullscreen;

- (instancetype)initWithURLString:(NSString*)urlString
                              profilePath:(NSString*)profilePath
                                ephemeral:(BOOL)ephemeral
                                 delegate:(id<BrowserChromePageDelegate>)delegate;
@end

namespace openarc {

// Sets Chrome's hooks to OpenArc's pages and starts the downloads watch, once Chrome's browser process is up.
void StartPages();
// Chrome is quitting: pages stop asking for new contents.
void StopPages();

// `elements` without the hidden windows Chrome's own interface lives in.
NSArray* WithoutHostWindows(NSArray* elements);

void CancelDownload(NSString* downloadID);
void AcceptInsecureDownload(NSString* downloadID);
// Sets cookies imported from another browser in a profile (nil: the default one), as CEF's cookie manager does;
// the number accepted.
NSInteger ImportCookies(NSArray<NSDictionary<NSString*, id>*>* cookies, NSString* profilePath, BOOL ephemeral);
// All of a profile's cookies, as CEF's cookie visitor reports them; `completion` runs on the main thread.
void CopyCookies(NSString* profilePath, BOOL ephemeral, void (^completion)(NSArray<NSDictionary<NSString*, id>*>*));
// The folder downloads go to in every profile; empty leaves Chrome's own.
void SetDownloadDirectory(NSString* path);
void SetDownloadDirectoryResolver(NSString* (^resolver)(NSString*));
// The side the app docks Developer Tools at now (0 right, 1 bottom, 2 left, 3 a window of their own): the open
// tools of OpenArc's pages show their close button while docked.
void SetDevToolsDockSide(NSInteger side);

// What one of OpenArc's scripts in a frame posted over the page bridge (page_bridge.mm): to the page's delegate.
void PageBridgeMessage(content::RenderFrameHost* frame, const std::string& channel, const std::string& json,
                       NSData* data);

// The page of `context` the user was last in, for what Chrome runs on the page in use (an extension's action).
content::WebContents* LastPageContents(content::BrowserContext* context);

// OpenArc's page of `contents`, nil for Chrome's own.
OpenArcChromePage* PageForContents(const content::WebContents* contents);

// Sets the hook that lays out the Mac context menu of OpenArc's pages (context_menu.mm).
void StartContextMenus();

}  // namespace openarc

#endif  // OPENARC_CHROME_PAGE_H_
